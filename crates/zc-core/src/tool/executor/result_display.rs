//! Port of `apps/zcode-cli/packages/core/src/tool/executor/result-display.ts`: the display
//! payload a tool result carries next to its model content (the UI's view of the result).
//!
//! The original's `createToolResultDisplay` stands here in two functions:
//! - [`on_executor::create_tool_result_display_with`] is the whole dispatcher, with the original's
//!   options: Bash, computer use, node REPL, the workflow displays, MCP, SendMessage, TaskStop,
//!   TaskOutput and RespondToCoordinator, then the file diff. Whoever ports a call of the original
//!   calls this one.
//! - [`create_tool_result_display`] is its last branch alone, the file diff of an output with a
//!   string `filePath` and a `structuredPatch` of hunks, with its bounds (at most 8 hunks and 160
//!   lines, then `truncated`). It answers `None` for every other display. The chat screen calls it.

use serde_json::Value;
use zc_contracts::tools::tool_result_metadata::{
    FileDiffToolResultDisplayPayload, ToolResultDisplayDiffHunk, ToolResultDisplayPayload,
};
use zc_contracts::tools::write::DiffHunk;

use crate::tool::diff::count_patch_lines;

const MAX_DISPLAY_DIFF_HUNKS: usize = 8;
const MAX_DISPLAY_DIFF_LINES: usize = 160;

/// The file diff of a successful call of `tool_name` with `output`, when it has one.
pub fn create_tool_result_display(
    tool_name: &str,
    output: &Value,
) -> Option<ToolResultDisplayPayload> {
    if tool_name == "Bash" {
        // Bash has a display of its own (createBashResultDisplay), never a file diff.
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

/// The executor's forms of result-display.ts (lane t7): `createMcpToolDisplay` and
/// `createToolResultDisplay(toolName, output, { officialCua, mcp })` with every branch of the
/// original. The file-diff tail reaches the screen's [`super::create_tool_result_display`].
///
/// Differences: a payload is assembled as the JSON the original returns and decoded into the
/// contracts type (the key set is the contract); `JSON.stringify` of a value that cannot be
/// stringified has no Rust counterpart (every `Value` stringifies); `slice` counts UTF-16 code
/// units as JavaScript does.
pub mod on_executor {
    use serde_json::{Map, Value, json};
    use zc_contracts::interfaces::mcp_port::ZCODE_MCP_NODE_REPL_CUA_APP_META_KEY;
    use zc_contracts::tools::respond_to_coordinator::{
        RESPOND_TO_COORDINATOR_TOOL_NAME, respond_to_coordinator_output_schema,
    };
    use zc_contracts::tools::send_message::{SEND_MESSAGE_TOOL_NAME, send_message_output_schema};
    use zc_contracts::tools::task_output::{TASK_OUTPUT_TOOL_NAME, task_output_result_schema};
    use zc_contracts::tools::task_stop::{TASK_STOP_TOOL_NAME, task_stop_output_schema};
    use zc_contracts::tools::tool_result_metadata::{
        CUA_TARGET_APP_DISPLAY_META_KEY, MCP_TOOL_DISPLAY_MAX_DESCRIPTION_CHARS,
        MCP_TOOL_DISPLAY_MAX_NAME_CHARS, TASK_OUTPUT_DISPLAY_MAX_OUTPUT_CHARS,
        TASK_OUTPUT_DISPLAY_MAX_STATUS_CHARS, ToolResultDisplayPayload,
        cua_target_app_display_schema, node_repl_cua_app_display_schema,
    };
    use zc_cua::request_access_contract::{
        CUA_REQUEST_ACCESS_STATUS_META_KEY, cua_request_access_status_schema,
    };
    use zc_json::number::is_js_whitespace;
    use zc_shared::mcp_apps::contract::{
        MCP_APPS_CONTENT_MAX_BYTES, MCP_APPS_STRUCTURED_CONTENT_MAX_BYTES,
        MCP_APPS_WIDGET_META_MAX_BYTES,
    };
    use zc_shared::official_mcp_tool_error::parse_official_mcp_tool_error;

    use crate::tool::executor::bash_result_display::create_bash_result_display;
    use crate::tool::executor::create_workflow_display::create_create_workflow_display;
    use crate::tool::executor::display_text::bound_display_text;
    use crate::tool::executor::workflow_observation_display::create_workflow_observation_display;
    use crate::tool::types::ToolMetadataMcpPresentation;

    const MAX_SEND_MESSAGE_DISPLAY_FIELD_BYTES: usize = 4 * 1024;
    const MAX_TASK_STOP_DISPLAY_FIELD_BYTES: usize = 16 * 1024;
    /// `MAX_NODE_REPL_DISPLAY_IMAGE_BASE64_BYTES`.
    pub const MAX_NODE_REPL_DISPLAY_IMAGE_BASE64_BYTES: usize = 200 * 1024;
    const MAX_NODE_REPL_DISPLAY_IMAGES: usize = 2;
    const MAX_CUA_DISPLAY_FIELD_BYTES: usize = 32 * 1024;
    const MAX_CUA_INLINE_MEDIA_BYTES: usize = 256 * 1024;
    const MAX_CUA_INLINE_MEDIA_TOTAL_BYTES: usize = 512 * 1024;

    /// The `options` of [`create_tool_result_display_with`].
    #[derive(Debug, Clone, Copy, Default)]
    pub struct CreateToolResultDisplayOptions<'a> {
        /// `officialCua`
        pub official_cua: bool,
        /// `mcp`
        pub mcp: Option<&'a ToolMetadataMcpPresentation>,
    }

    fn decode(payload: Value) -> Option<ToolResultDisplayPayload> {
        serde_json::from_value(payload).ok()
    }

    fn js_trim(value: &str) -> &str {
        value.trim_matches(is_js_whitespace)
    }

    /// `value.slice(0, max)` in UTF-16 code units.
    fn slice_utf16(value: &str, max: usize) -> String {
        let units: Vec<u16> = value.encode_utf16().take(max).collect();
        String::from_utf16_lossy(&units)
    }

    /// `boundMcpDisplayText(value, maxChars)`.
    fn bound_mcp_display_text(value: &str, max_chars: usize) -> Option<String> {
        let trimmed = js_trim(value);
        if trimmed.is_empty() {
            return None;
        }
        let mut units: Vec<u16> = trimmed.encode_utf16().take(max_chars).collect();
        // A cut after a high surrogate drops the half character.
        if units
            .last()
            .is_some_and(|unit| (0xd800..=0xdbff).contains(unit))
        {
            units.pop();
        }
        Some(String::from_utf16_lossy(&units))
    }

    /// `boundJsonText(value, maxBytes)`: `Ok(text)` within the limit, `Err(bytes)` over it.
    fn bound_json_text(value: Option<&Value>, max_bytes: usize) -> Option<Result<String, usize>> {
        let value = value.filter(|value| !value.is_null())?;
        let text = zc_json::stringify::to_string(value);
        let bytes = text.len();
        Some(if bytes <= max_bytes {
            Ok(text)
        } else {
            Err(bytes)
        })
    }

    /// `createMcpToolDisplay(metadata, output?)`.
    pub fn create_mcp_tool_display(
        metadata: Option<&ToolMetadataMcpPresentation>,
    ) -> Option<ToolResultDisplayPayload> {
        create_mcp_tool_display_for(metadata, None)
    }

    /// `createMcpToolDisplay(metadata, output)`.
    pub fn create_mcp_tool_display_for(
        metadata: Option<&ToolMetadataMcpPresentation>,
        output: Option<&Value>,
    ) -> Option<ToolResultDisplayPayload> {
        let metadata = metadata?;
        let server_name =
            bound_mcp_display_text(&metadata.server_name, MCP_TOOL_DISPLAY_MAX_NAME_CHARS)?;
        let tool_name =
            bound_mcp_display_text(&metadata.tool_name, MCP_TOOL_DISPLAY_MAX_NAME_CHARS)?;
        let description = metadata
            .description
            .as_deref()
            .filter(|description| !description.is_empty())
            .and_then(|description| {
                bound_mcp_display_text(description, MCP_TOOL_DISPLAY_MAX_DESCRIPTION_CHARS)
            });
        let unavailable = if metadata.official == Some(true) {
            read_official_mcp_unavailable(output)
        } else {
            None
        };
        let ui = create_mcp_tool_display_ui(metadata, output);
        let mut payload = Map::new();
        payload.insert("kind".into(), json!("mcp_tool"));
        payload.insert("serverName".into(), json!(server_name));
        payload.insert("toolName".into(), json!(tool_name));
        if let Some(description) = description.filter(|description| !description.is_empty()) {
            payload.insert("description".into(), json!(description));
        }
        if let Some(unavailable) = unavailable {
            payload.insert("unavailable".into(), unavailable);
        }
        if let Some(ui) = ui {
            payload.insert("ui".into(), ui);
        }
        decode(Value::Object(payload))
    }

    /// `createMcpToolDisplayUi(metadata, output)`.
    fn create_mcp_tool_display_ui(
        metadata: &ToolMetadataMcpPresentation,
        output: Option<&Value>,
    ) -> Option<Value> {
        let descriptor = serde_json::to_value(metadata.ui.as_ref()?).ok()?;
        let plugin_id = bound_mcp_display_text(
            metadata
                .plugin_id
                .as_deref()
                .unwrap_or(&metadata.server_name),
            MCP_TOOL_DISPLAY_MAX_NAME_CHARS,
        )?;
        let record = output.and_then(Value::as_object);
        let structured = bound_json_text(
            record.and_then(|record| record.get("structuredContent")),
            MCP_APPS_STRUCTURED_CONTENT_MAX_BYTES,
        );
        let meta = bound_json_text(
            record.and_then(|record| record.get("_meta")),
            MCP_APPS_WIDGET_META_MAX_BYTES,
        );
        let content = bound_json_text(
            record
                .and_then(|record| record.get("content"))
                .filter(|content| content.is_array()),
            MCP_APPS_CONTENT_MAX_BYTES,
        );
        let dropped: Vec<usize> = [&structured, &meta, &content]
            .into_iter()
            .filter_map(|item| match item {
                Some(Err(bytes)) => Some(*bytes),
                _ => None,
            })
            .collect();
        let field = |key: &str| descriptor.get(key).filter(|value| !value.is_null());
        let mut ui = Map::new();
        ui.insert("pluginId".into(), json!(plugin_id));
        ui.insert(
            "resourceUri".into(),
            field("resourceUri").cloned().unwrap_or(Value::Null),
        );
        if let Some(mode) = field("preferredDisplayMode").filter(|mode| mode.as_str() != Some("")) {
            ui.insert("preferredDisplayMode".into(), mode.clone());
        }
        if let Some(border) = field("prefersBorder") {
            ui.insert("prefersBorder".into(), border.clone());
        }
        if let Some(csp) = field("csp") {
            ui.insert("csp".into(), csp.clone());
        }
        for (key, item) in [
            ("structuredContent", &structured),
            ("widgetMeta", &meta),
            ("content", &content),
        ] {
            if let Some(Ok(text)) = item {
                ui.insert(key.into(), json!(text));
            }
        }
        if !dropped.is_empty() {
            ui.insert("truncated".into(), json!(true));
            ui.insert(
                "truncatedBytes".into(),
                json!(dropped.iter().sum::<usize>()),
            );
        }
        if record.and_then(|record| record.get("isError")) == Some(&Value::Bool(true)) {
            ui.insert("isError".into(), json!(true));
        }
        if let Some(surface) = field("surface").filter(|surface| surface.as_str() != Some("")) {
            ui.insert("surface".into(), surface.clone());
        }
        if field("showInline") == Some(&Value::Bool(true)) {
            ui.insert("showInline".into(), json!(true));
        }
        Some(Value::Object(ui))
    }

    /// `readOfficialMcpUnavailable(output)`.
    fn read_official_mcp_unavailable(output: Option<&Value>) -> Option<Value> {
        let output = output?.as_object()?;
        if output.get("isError") != Some(&Value::Bool(true)) {
            return None;
        }
        for block in output.get("content")?.as_array()? {
            let Some(block) = block.as_object() else {
                continue;
            };
            if block.get("type").and_then(Value::as_str) != Some("text") {
                continue;
            }
            let Some(text) = block.get("text").and_then(Value::as_str) else {
                continue;
            };
            if let Some(parsed) = parse_official_mcp_tool_error(text) {
                return Some(json!({ "code": parsed.code }));
            }
        }
        None
    }

    /// `createToolResultDisplay(toolName, output, options?)`.
    pub fn create_tool_result_display_with(
        tool_name: &str,
        output: &Value,
        options: CreateToolResultDisplayOptions<'_>,
    ) -> Option<ToolResultDisplayPayload> {
        if tool_name == "Bash" {
            return create_bash_result_display(output);
        }
        if let Some(cua_tool_name) = read_cua_tool_name(tool_name) {
            return create_cua_tool_result_display(&cua_tool_name, output, options.official_cua);
        }
        if let Some(display) = create_node_repl_display(tool_name, output) {
            return Some(display);
        }
        if let Some(display) = create_create_workflow_display(tool_name, output) {
            return Some(display);
        }
        if let Some(display) = create_workflow_observation_display(tool_name, output) {
            return Some(display);
        }
        if let Some(mcp) = options.mcp {
            return create_mcp_tool_display_for(Some(mcp), Some(output));
        }
        if tool_name == SEND_MESSAGE_TOOL_NAME {
            let parsed = zc_schema::zod3::parse(&send_message_output_schema(), output).ok()?;
            let bounded = |key: &str| {
                parsed.get(key).and_then(Value::as_str).map(|text| {
                    bound_display_text(text, MAX_SEND_MESSAGE_DISPLAY_FIELD_BYTES).value
                })
            };
            let mut payload = Map::new();
            payload.insert("kind".into(), json!("local_agent_message"));
            payload.insert(
                "status".into(),
                parsed.get("status").cloned().unwrap_or(Value::Null),
            );
            if let Some(error) = bounded("error") {
                payload.insert("error".into(), json!(error));
            }
            if let Some(message) = bounded("message") {
                payload.insert("message".into(), json!(message));
            }
            return decode(Value::Object(payload));
        }
        if tool_name == TASK_STOP_TOOL_NAME {
            let parsed = zc_schema::zod3::parse(&task_stop_output_schema(), output).ok()?;
            let text = |key: &str| parsed.get(key).and_then(Value::as_str).map(str::to_string);
            let task_id = text("task_id").unwrap_or_default();
            let raw_command = text("command");
            let command = raw_command
                .as_deref()
                .map(|command| bound_display_text(command, MAX_TASK_STOP_DISPLAY_FIELD_BYTES));
            let message = bound_display_text(
                &compact_task_stop_display_message(
                    raw_command.as_deref(),
                    &text("message").unwrap_or_default(),
                    &task_id,
                ),
                MAX_TASK_STOP_DISPLAY_FIELD_BYTES,
            );
            let truncated =
                command.as_ref().is_some_and(|command| command.truncated) || message.truncated;
            let mut payload = Map::new();
            payload.insert("kind".into(), json!("task_stop"));
            payload.insert("taskId".into(), json!(task_id));
            payload.insert(
                "taskType".into(),
                parsed.get("task_type").cloned().unwrap_or(Value::Null),
            );
            if let Some(command) = command {
                payload.insert("command".into(), json!(command.value));
            }
            payload.insert("message".into(), json!(message.value));
            if truncated {
                payload.insert("truncated".into(), json!(true));
            }
            return decode(Value::Object(payload));
        }
        if tool_name == TASK_OUTPUT_TOOL_NAME {
            let parsed = zc_schema::zod3::parse(&task_output_result_schema(), output).ok()?;
            let task = parsed.get("task").filter(|task| task.is_object());
            let task_status = task
                .and_then(|task| task.get("status"))
                .and_then(Value::as_str)
                .map(|status| slice_utf16(js_trim(status), TASK_OUTPUT_DISPLAY_MAX_STATUS_CHARS));
            let full_output = task
                .and_then(|task| task.get("output"))
                .and_then(Value::as_str)
                .map(|output| output.trim_end_matches(is_js_whitespace).to_string());
            let has_output = full_output
                .as_deref()
                .is_some_and(|output| !js_trim(output).is_empty());
            let truncated = has_output
                && full_output.as_deref().is_some_and(|output| {
                    output.encode_utf16().count() > TASK_OUTPUT_DISPLAY_MAX_OUTPUT_CHARS
                });
            let mut payload = Map::new();
            payload.insert("kind".into(), json!("task_output"));
            payload.insert(
                "retrievalStatus".into(),
                parsed
                    .get("retrieval_status")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            if let Some(task_status) = task_status.filter(|status| !status.is_empty()) {
                payload.insert("taskStatus".into(), json!(task_status));
            }
            if has_output {
                payload.insert(
                    "output".into(),
                    json!(slice_utf16(
                        full_output.as_deref().unwrap_or_default(),
                        TASK_OUTPUT_DISPLAY_MAX_OUTPUT_CHARS
                    )),
                );
            }
            if truncated {
                payload.insert("truncated".into(), json!(true));
            }
            return decode(Value::Object(payload));
        }
        if tool_name == RESPOND_TO_COORDINATOR_TOOL_NAME {
            let parsed =
                zc_schema::zod3::parse(&respond_to_coordinator_output_schema(), output).ok()?;
            return decode(json!({
                "kind": "respond_to_coordinator",
                "status": parsed.get("status").cloned().unwrap_or(Value::Null),
            }));
        }
        super::create_tool_result_display(tool_name, output)
    }

    /// `readCuaToolName(toolName)`.
    fn read_cua_tool_name(tool_name: &str) -> Option<String> {
        let normalized = js_trim(tool_name).to_lowercase().replace('-', "_");
        if !normalized.contains("computer_use") {
            return None;
        }
        let last_separator = normalized.rfind("__")?;
        let action = &normalized[last_separator + 2..];
        (!action.is_empty()).then(|| action.to_string())
    }

    /// `Buffer.byteLength(data, "base64")`: the decoded size Node computes from the length and
    /// the trailing `=` padding.
    fn base64_byte_length(data: &str) -> usize {
        let bytes = data.as_bytes();
        let mut length = bytes.len();
        if length > 0 && bytes[length - 1] == b'=' {
            length -= 1;
        }
        if length > 1 && bytes[length - 1] == b'=' {
            length -= 1;
        }
        (length * 3) >> 2
    }

    /// `createCuaToolResultDisplay(toolName, output, officialCua)`.
    fn create_cua_tool_result_display(
        tool_name: &str,
        output: &Value,
        official_cua: bool,
    ) -> Option<ToolResultDisplayPayload> {
        let empty = Map::new();
        let result = output.as_object().unwrap_or(&empty);
        let content: &[Value] = result
            .get("content")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice);
        let text = content
            .iter()
            .filter_map(Value::as_object)
            .filter(|item| item.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        let structured_content = result.get("structuredContent");
        let error_record = structured_content
            .and_then(Value::as_object)
            .and_then(|record| record.get("error"))
            .and_then(Value::as_object);
        let structured_json = structured_content.map(|value| {
            bound_display_text(
                &zc_json::stringify::to_string(value),
                MAX_CUA_DISPLAY_FIELD_BYTES,
            )
        });
        let bounded_text =
            (!text.is_empty()).then(|| bound_display_text(&text, MAX_CUA_DISPLAY_FIELD_BYTES));
        let mut media: Vec<Value> = Vec::new();
        let mut inline_media_bytes = 0usize;
        let mut media_truncated = false;
        for item in content.iter().filter_map(Value::as_object) {
            let (Some("image"), Some(mime_type), Some(data)) = (
                item.get("type").and_then(Value::as_str),
                item.get("mimeType").and_then(Value::as_str),
                item.get("data").and_then(Value::as_str),
            ) else {
                continue;
            };
            let decoded_bytes = base64_byte_length(data);
            if media.len() >= 4 {
                media_truncated = true;
                break;
            }
            if decoded_bytes > MAX_CUA_INLINE_MEDIA_BYTES
                || inline_media_bytes + decoded_bytes > MAX_CUA_INLINE_MEDIA_TOTAL_BYTES
            {
                media_truncated = true;
                continue;
            }
            inline_media_bytes += decoded_bytes;
            media.push(json!({ "mimeType": mime_type, "data": data }));
        }
        let truncated = media_truncated
            || structured_json.as_ref().is_some_and(|json| json.truncated)
            || bounded_text.as_ref().is_some_and(|text| text.truncated);
        let meta = result.get("_meta").and_then(Value::as_object);
        let target_app = if official_cua {
            meta.and_then(|meta| meta.get(CUA_TARGET_APP_DISPLAY_META_KEY))
                .and_then(|value| {
                    zc_schema::zod3::parse(&cua_target_app_display_schema(), value).ok()
                })
        } else {
            None
        };
        let permission_status = if official_cua && tool_name == "request_access" {
            meta.and_then(|meta| meta.get(CUA_REQUEST_ACCESS_STATUS_META_KEY))
                .and_then(|value| cua_request_access_status_schema().safe_parse(value).ok())
                .and_then(|status| serde_json::to_value(status).ok())
        } else {
            None
        };
        let mut payload = Map::new();
        payload.insert("kind".into(), json!("cua"));
        payload.insert("schemaVersion".into(), json!(1));
        payload.insert("toolName".into(), json!(tool_name));
        payload.insert(
            "status".into(),
            json!(if result.get("isError") == Some(&Value::Bool(true)) {
                "failed"
            } else {
                "success"
            }),
        );
        if let Some(structured_json) = structured_json {
            payload.insert("structuredContent".into(), json!(structured_json.value));
        }
        if let Some(bounded_text) = bounded_text {
            payload.insert("text".into(), json!(bounded_text.value));
        }
        if let Some(code) = error_record
            .and_then(|record| record.get("code"))
            .filter(|code| code.is_string())
        {
            payload.insert("errorCode".into(), code.clone());
        }
        if let Some(action) = error_record
            .and_then(|record| record.get("suggested_action"))
            .filter(|action| action.is_string())
        {
            payload.insert("suggestedAction".into(), action.clone());
        }
        if let Some(target_app) = target_app {
            payload.insert("targetApp".into(), target_app);
        }
        if let Some(permission_status) = permission_status {
            payload.insert("permissionStatus".into(), permission_status);
        }
        if !media.is_empty() {
            payload.insert("media".into(), Value::Array(media));
        }
        if truncated {
            payload.insert("truncated".into(), json!(true));
        }
        decode(Value::Object(payload))
    }

    /// `/^image\/[a-z0-9.+-]+$/iu`.
    fn is_image_mime_type(mime_type: &str) -> bool {
        let Some(rest) = mime_type
            .get(..6)
            .filter(|head| head.eq_ignore_ascii_case("image/"))
            .map(|_| &mime_type[6..])
        else {
            return false;
        };
        !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'))
    }

    /// `createNodeReplDisplay(toolName, output)`.
    fn create_node_repl_display(
        tool_name: &str,
        output: &Value,
    ) -> Option<ToolResultDisplayPayload> {
        if tool_name != "js" && tool_name != "mcp__node_repl__js" {
            return None;
        }
        let output = output.as_object()?;
        let list = |key: &str| {
            output
                .get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let mut candidates = list("images");
        candidates.extend(list("content"));
        let mut images: Vec<Value> = Vec::new();
        let mut truncated = false;
        for candidate in candidates.iter().filter_map(Value::as_object) {
            let mime_type = candidate.get("mimeType").and_then(Value::as_str);
            let encoded = match candidate.get("base64") {
                Some(Value::Null) | None => candidate.get("data"),
                other => other,
            }
            .and_then(Value::as_str);
            let (Some(mime_type), Some(encoded)) = (mime_type, encoded) else {
                continue;
            };
            if !is_image_mime_type(mime_type) {
                continue;
            }
            let base64 = if encoded.starts_with("data:") {
                encoded
                    .find(',')
                    .map_or(encoded, |comma| &encoded[comma + 1..])
            } else {
                encoded
            };
            if base64.is_empty() || base64.len() > MAX_NODE_REPL_DISPLAY_IMAGE_BASE64_BYTES {
                truncated = true;
                continue;
            }
            if images.len() >= MAX_NODE_REPL_DISPLAY_IMAGES {
                truncated = true;
                continue;
            }
            images.push(json!({ "base64": base64, "mimeType": mime_type }));
        }
        let app = output
            .get("_meta")
            .and_then(Value::as_object)
            .and_then(|meta| meta.get(ZCODE_MCP_NODE_REPL_CUA_APP_META_KEY))
            .and_then(|value| {
                zc_schema::zod3::parse(&node_repl_cua_app_display_schema(), value).ok()
            });
        if images.is_empty() && app.is_none() {
            return None;
        }
        let mut payload = Map::new();
        payload.insert("kind".into(), json!("node_repl_images"));
        if !images.is_empty() {
            payload.insert("images".into(), Value::Array(images));
        }
        if let Some(app) = app {
            payload.insert("app".into(), app);
        }
        if truncated {
            payload.insert("truncated".into(), json!(true));
        }
        decode(Value::Object(payload))
    }

    /// `compactTaskStopDisplayMessage(output)`.
    fn compact_task_stop_display_message(
        command: Option<&str>,
        message: &str,
        task_id: &str,
    ) -> String {
        let Some(command) = command else {
            return message.to_string();
        };
        let standard_message = format!("Successfully stopped task: {task_id} ({command})");
        if message == standard_message {
            format!("Successfully stopped task: {task_id}")
        } else {
            message.to_string()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use zc_shared::mcp_apps::contract::McpToolUiDescriptor;

        fn as_json(display: Option<ToolResultDisplayPayload>) -> Value {
            serde_json::to_value(display).unwrap()
        }

        fn presentation(server: &str, tool: &str) -> ToolMetadataMcpPresentation {
            ToolMetadataMcpPresentation {
                server_name: server.to_string(),
                tool_name: tool.to_string(),
                description: Some("Does things".to_string()),
                official: None,
                plugin_id: None,
                ui: None,
            }
        }

        /// lanes/t7/callees_probe.ts, lines `mcp-*` and `display-*`.
        #[test]
        fn displays_match_the_original() {
            let mcp = presentation("  srv  ", "tool");
            let plain = json!({"kind":"mcp_tool","serverName":"srv","toolName":"tool","description":"Does things"});
            assert_eq!(as_json(create_mcp_tool_display(Some(&mcp))), plain);
            assert_eq!(as_json(create_mcp_tool_display(None)), Value::Null);
            let mut blank = presentation(" ", "t");
            blank.description = None;
            assert_eq!(as_json(create_mcp_tool_display(Some(&blank))), Value::Null);

            let mut ui = mcp.clone();
            ui.plugin_id = Some("plug".to_string());
            ui.ui = Some(
                serde_json::from_value::<McpToolUiDescriptor>(
                    json!({"resourceUri":"ui://x/y","prefersBorder":false,"showInline":true}),
                )
                .unwrap(),
            );
            let output = json!({"structuredContent":{"a":1},"content":[{"type":"text","text":"hi"}],"isError":true});
            assert_eq!(
                as_json(create_mcp_tool_display_for(Some(&ui), Some(&output))),
                json!({"kind":"mcp_tool","serverName":"srv","toolName":"tool","description":"Does things","ui":{"pluginId":"plug","resourceUri":"ui://x/y","prefersBorder":false,"structuredContent":"{\"a\":1}","content":"[{\"type\":\"text\",\"text\":\"hi\"}]","isError":true,"showInline":true}})
            );

            let with_mcp = CreateToolResultDisplayOptions {
                official_cua: false,
                mcp: Some(&mcp),
            };
            assert_eq!(
                as_json(create_tool_result_display_with(
                    "mcp__srv__tool",
                    &json!({"content": []}),
                    with_mcp
                )),
                plain
            );
            let cua = json!({
                "content": [{"type":"text","text":"done"},{"type":"image","mimeType":"image/png","data":"QUJD"}],
                "structuredContent": {"error": {"code":"E1","suggested_action":"retry"}},
                "isError": true,
            });
            assert_eq!(
                as_json(create_tool_result_display_with(
                    "mcp__computer-use__Click",
                    &cua,
                    CreateToolResultDisplayOptions::default()
                )),
                json!({"kind":"cua","schemaVersion":1,"toolName":"click","status":"failed","structuredContent":"{\"error\":{\"code\":\"E1\",\"suggested_action\":\"retry\"}}","text":"done","errorCode":"E1","suggestedAction":"retry","media":[{"mimeType":"image/png","data":"QUJD"}]})
            );
            let node = json!({"images":[{"mimeType":"image/png","base64":"data:image/png;base64,QUJD"},{"mimeType":"text/plain","data":"x"}]});
            assert_eq!(
                as_json(create_tool_result_display_with(
                    "js",
                    &node,
                    CreateToolResultDisplayOptions::default()
                )),
                json!({"kind":"node_repl_images","images":[{"base64":"QUJD","mimeType":"image/png"}]})
            );
            for (name, output) in [
                ("RespondToCoordinator", json!({"status":"sent"})),
                ("Read", json!({"text":"x"})),
            ] {
                assert_eq!(
                    as_json(create_tool_result_display_with(
                        name,
                        &output,
                        CreateToolResultDisplayOptions::default()
                    )),
                    Value::Null,
                    "{name}"
                );
            }
        }
    }
}
