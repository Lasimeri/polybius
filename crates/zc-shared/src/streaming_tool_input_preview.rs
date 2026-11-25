//! Port of `packages/shared/src/streaming-tool-input-preview.ts`: previews of tool call input
//! while it streams, and the budget that decides when a preview is materialised.
//!
//! Differences from the TypeScript:
//! - Lengths are UTF-16 code units (`string.length`), through `zc_json::utf16`.
//! - `now` defaults to `Date.now()` in the TypeScript; here an absent `now` reads the wall time
//!   of `zc_rt::SystemClock`.
//! - `JSON.parse` is `serde_json`. The one input class where they differ is a lone surrogate
//!   escape (`"\ud800"`): JavaScript accepts it, `serde_json` rejects it, and a partial string
//!   field holding one falls back to the best-effort decoding.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;
use zc_rt::Clock;

/// The accumulated state of one streaming tool input.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeStreamingToolInputState {
    /// How many deltas arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_count: Option<u64>,
    /// When the last preview was materialised (ms since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_preview_at: Option<i64>,
    /// The UTF-16 length of the raw input at the last preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_preview_raw_input_length: Option<u64>,
    /// The raw JSON text so far.
    pub raw_input: String,
}

/// A preview of the tool input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeStreamingToolInputPreview {
    /// Whether the input is complete.
    pub complete: bool,
    /// The complete input, or the object of the string fields read so far.
    pub input: Value,
    /// The raw JSON text so far.
    pub raw_input: String,
}

/// How previews are materialised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ZCodeStreamingToolInputPreviewMode {
    /// `"active-live"`
    ActiveLive,
    /// `"background-summary"`
    BackgroundSummary,
}

/// The deltas up to this count are previewed eagerly.
pub const ZCODE_ACTIVE_STREAMING_TOOL_INPUT_EAGER_DELTA_COUNT: u64 = 1;
/// The time budget between previews of an active input.
pub const ZCODE_ACTIVE_STREAMING_TOOL_INPUT_PREVIEW_MIN_INTERVAL_MS: i64 = 750;
/// The raw growth (UTF-16 units) that materialises a preview of an active input at once.
pub const ZCODE_ACTIVE_STREAMING_TOOL_INPUT_PREVIEW_MIN_RAW_GROWTH: u64 = 8 * 1024;
/// The time budget between previews of a file tool (Write, Edit).
pub const ZCODE_FILE_STREAMING_TOOL_INPUT_PREVIEW_MIN_INTERVAL_MS: i64 = 1_000;
/// Above this raw length (UTF-16 units) the time budget alone no longer materialises a preview.
pub const ZCODE_ACTIVE_STREAMING_TOOL_INPUT_TIME_BUDGET_MAX_RAW_INPUT: u64 =
    ZCODE_ACTIVE_STREAMING_TOOL_INPUT_PREVIEW_MIN_RAW_GROWTH;

const PARTIAL_JSON_STRING_FIELD_KEYS: [&str; 24] = [
    "file_path",
    "filePath",
    "path",
    "target_path",
    "targetPath",
    "filename",
    "file",
    "content",
    "new_string",
    "newString",
    "new_text",
    "newText",
    "old_string",
    "oldString",
    "old_text",
    "oldText",
    "command",
    "description",
    "title",
    "pattern",
    "replacement",
    // The body of ExitPlanMode is in the plan field. With it in the partial JSON preview, the
    // plan card and the side details update from the first streamed chunk instead of appearing
    // suddenly at input_end.
    "plan",
    // The script and name of CreateWorkflow: the streaming draft scans the sites while the model
    // is still writing the script, so a partial script enters the preview from the first chunk.
    "name",
    "script",
];

/// Appends one delta to the state.
pub fn append_zcode_streaming_tool_input_delta(
    state: Option<&ZCodeStreamingToolInputState>,
    delta: &str,
) -> ZCodeStreamingToolInputState {
    let base = state.cloned().unwrap_or_default();
    ZCodeStreamingToolInputState {
        delta_count: Some(base.delta_count.unwrap_or(0) + 1),
        raw_input: format!("{}{delta}", base.raw_input),
        ..base
    }
}

/// The preview of the input: the complete input when given or when the raw text parses,
/// otherwise the string fields read from the partial JSON.
pub fn build_zcode_streaming_tool_input_preview(
    raw_input: &str,
    complete_input: Option<Value>,
) -> ZCodeStreamingToolInputPreview {
    if let Some(input) = complete_input {
        return ZCodeStreamingToolInputPreview {
            complete: true,
            input,
            raw_input: raw_input.to_owned(),
        };
    }

    if let Ok(value) = serde_json::from_str::<Value>(raw_input) {
        return ZCodeStreamingToolInputPreview {
            complete: true,
            input: value,
            raw_input: raw_input.to_owned(),
        };
    }

    ZCodeStreamingToolInputPreview {
        complete: false,
        input: read_partial_json_object_preview(raw_input)
            .map(Value::Object)
            .unwrap_or_else(|| Value::Object(Map::new())),
        raw_input: raw_input.to_owned(),
    }
}

/// The options of [`should_materialize_zcode_streaming_tool_input_preview`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShouldMaterializeZCodeStreamingToolInputPreviewOptions {
    /// The preview mode.
    pub mode: Option<ZCodeStreamingToolInputPreviewMode>,
    /// The current time (ms since the epoch).
    pub now: Option<i64>,
    /// The tool name.
    pub tool_name: Option<String>,
}

fn now_or_wall(now: Option<i64>) -> i64 {
    now.unwrap_or_else(|| zc_rt::SystemClock::new().wall_ms())
}

/// Whether a preview should be materialised for the state now.
pub fn should_materialize_zcode_streaming_tool_input_preview(
    state: &ZCodeStreamingToolInputState,
    options: &ShouldMaterializeZCodeStreamingToolInputPreviewOptions,
) -> bool {
    if options.mode == Some(ZCodeStreamingToolInputPreviewMode::BackgroundSummary) {
        return false;
    }
    let delta_count = state.delta_count.unwrap_or(0);
    if delta_count <= ZCODE_ACTIVE_STREAMING_TOOL_INPUT_EAGER_DELTA_COUNT {
        return true;
    }
    let last_preview_at = state.last_preview_at.unwrap_or(0);
    if is_zcode_file_streaming_tool_input_preview_tool(options.tool_name.as_deref()) {
        // Performance fix: a partial Write/Edit JSON triggers a full content recovery and a
        // line diff. Large chunks must not bypass the one-second window, or the faster the model
        // writes, the more often the UI would update.
        return now_or_wall(options.now) - last_preview_at
            >= ZCODE_FILE_STREAMING_TOOL_INPUT_PREVIEW_MIN_INTERVAL_MS;
    }
    let last_preview_raw_input_length = state.last_preview_raw_input_length.unwrap_or(0) as i64;
    let raw_length = zc_json::utf16::len(&state.raw_input) as i64;
    let raw_growth = raw_length - last_preview_raw_input_length;
    if raw_growth >= ZCODE_ACTIVE_STREAMING_TOOL_INPUT_PREVIEW_MIN_RAW_GROWTH as i64 {
        return true;
    }
    let interval_elapsed = now_or_wall(options.now) - last_preview_at
        >= ZCODE_ACTIVE_STREAMING_TOOL_INPUT_PREVIEW_MIN_INTERVAL_MS;
    if !interval_elapsed {
        return false;
    }
    // Performance fix: providers usually push large Write/Edit arguments in slow chunks of
    // about 4 KB. With only the time budget, an active task would still parse the accumulated
    // JSON on every chunk; beyond small inputs the raw growth decides instead.
    raw_length <= ZCODE_ACTIVE_STREAMING_TOOL_INPUT_TIME_BUDGET_MAX_RAW_INPUT as i64
}

/// Whether the tool is a file tool (`write` or `edit`, any case, surrounding space ignored).
pub fn is_zcode_file_streaming_tool_input_preview_tool(tool_name: Option<&str>) -> bool {
    let Some(tool_name) = tool_name else {
        return false;
    };
    let normalized = tool_name.trim_matches(is_js_whitespace).to_lowercase();
    normalized == "write" || normalized == "edit"
}

/// Records that a preview was materialised now.
pub fn mark_zcode_streaming_tool_input_preview_materialized(
    state: &mut ZCodeStreamingToolInputState,
    now: Option<i64>,
) {
    state.last_preview_at = Some(now_or_wall(now));
    state.last_preview_raw_input_length = Some(zc_json::utf16::len(&state.raw_input) as u64);
}

fn read_partial_json_object_preview(raw_input: &str) -> Option<Map<String, Value>> {
    let mut preview = Map::new();
    for (key, pattern) in field_patterns() {
        if let Some(value) = read_partial_json_string_field(raw_input, pattern) {
            preview.insert((*key).to_owned(), Value::String(value));
        }
    }
    (!preview.is_empty()).then_some(preview)
}

fn field_patterns() -> &'static [(&'static str, JsRegex)] {
    static PATTERNS: OnceLock<Vec<(&'static str, JsRegex)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        PARTIAL_JSON_STRING_FIELD_KEYS
            .iter()
            .map(|&key| {
                let pattern = format!(r#""{}"\s*:\s*""#, escape_reg_exp(key));
                let regex = JsRegex::new(&pattern, "")
                    .expect("an escaped field key forms a valid expression");
                (key, regex)
            })
            .collect()
    })
}

fn read_partial_json_string_field(raw_input: &str, pattern: &JsRegex) -> Option<String> {
    let found = pattern.find(raw_input)?;

    let mut encoded = String::new();
    let mut escaped = false;
    let mut closed = false;
    for char in raw_input[found.end()..].chars() {
        if escaped {
            encoded.push('\\');
            encoded.push(char);
            escaped = false;
            continue;
        }
        if char == '\\' {
            escaped = true;
            continue;
        }
        if char == '"' {
            closed = true;
            break;
        }
        encoded.push(char);
    }
    if escaped {
        encoded.push('\\');
    }

    Some(decode_json_string_segment(&encoded, closed))
}

fn decode_json_string_segment(encoded: &str, closed: bool) -> String {
    let normalized = if closed {
        encoded.to_owned()
    } else {
        trim_dangling_json_escape(encoded)
    };
    match serde_json::from_str::<String>(&format!("\"{normalized}\"")) {
        Ok(decoded) => decoded,
        Err(_) => decode_json_string_segment_best_effort(&normalized),
    }
}

fn trim_dangling_json_escape(value: &str) -> String {
    static PATTERNS: OnceLock<(JsRegex, JsRegex)> = OnceLock::new();
    let (unicode, backslash) = PATTERNS.get_or_init(|| {
        (
            JsRegex::new(r"\\u[0-9a-fA-F]{0,3}$", "").expect("valid dangling escape pattern"),
            JsRegex::new(r"\\$", "").expect("valid trailing backslash pattern"),
        )
    });
    backslash.replace(&unicode.replace(value, ""), "")
}

fn decode_json_string_segment_best_effort(value: &str) -> String {
    value
        .replace("\\n", "\n")
        .replace("\\r", "\r")
        .replace("\\t", "\t")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
}

fn escape_reg_exp(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for char in value.chars() {
        if ".*+?^${}()|[]\\".contains(char) {
            out.push('\\');
        }
        out.push(char);
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn options(
        mode: Option<ZCodeStreamingToolInputPreviewMode>,
        now: Option<i64>,
        tool_name: Option<&str>,
    ) -> ShouldMaterializeZCodeStreamingToolInputPreviewOptions {
        ShouldMaterializeZCodeStreamingToolInputPreviewOptions {
            mode,
            now,
            tool_name: tool_name.map(str::to_owned),
        }
    }

    // From test/streamingToolInputPreview.test.ts.
    #[test]
    fn extracts_file_path_and_growing_content_from_partial_json() {
        let first = append_zcode_streaming_tool_input_delta(
            None,
            r#"{"file_path":"src/app.ts","content":"line 1\n"#,
        );
        let second = append_zcode_streaming_tool_input_delta(Some(&first), "line 2");
        let preview = build_zcode_streaming_tool_input_preview(&second.raw_input, None);
        assert_eq!(first.delta_count, Some(1));
        assert_eq!(second.delta_count, Some(2));
        assert!(!preview.complete);
        assert_eq!(preview.input["file_path"], json!("src/app.ts"));
        assert_eq!(preview.input["content"], json!("line 1\nline 2"));
    }

    #[test]
    fn extracts_a_growing_plan() {
        let preview = build_zcode_streaming_tool_input_preview(
            r##"{"plan":"# 实施计划\n\n- 第一步\n- 第二"##,
            None,
        );
        assert!(!preview.complete);
        assert_eq!(
            preview.input,
            json!({"plan": "# 实施计划\n\n- 第一步\n- 第二"})
        );
    }

    #[test]
    fn prefers_the_complete_input() {
        let preview = build_zcode_streaming_tool_input_preview(
            r#"{"file_path":"old.ts""#,
            Some(json!({"file_path": "src/final.ts", "content": "done"})),
        );
        assert!(preview.complete);
        assert_eq!(
            preview.input,
            json!({"file_path": "src/final.ts", "content": "done"})
        );
    }

    #[test]
    fn extracts_a_title_and_a_workflow_script() {
        let preview = build_zcode_streaming_tool_input_preview(
            r#"{"code":"await openPage();","title":"打开目标页面"#,
            None,
        );
        assert!(!preview.complete);
        assert_eq!(preview.input["title"], json!("打开目标页面"));
        let preview = build_zcode_streaming_tool_input_preview(
            r#"{"name":"Research pipeline","script":"phase(\"plan\");\nconst p = agent(\"pl"#,
            None,
        );
        assert!(!preview.complete);
        assert_eq!(preview.input["name"], json!("Research pipeline"));
        assert_eq!(
            preview.input["script"],
            json!("phase(\"plan\");\nconst p = agent(\"pl")
        );
    }

    #[test]
    fn budgets_active_previews_and_keeps_background_as_tombstone() {
        let mut first = append_zcode_streaming_tool_input_delta(None, r#"{"content":"a"#);
        assert!(should_materialize_zcode_streaming_tool_input_preview(
            &first,
            &options(None, None, None)
        ));
        mark_zcode_streaming_tool_input_preview_materialized(&mut first, Some(1_000));
        let second = append_zcode_streaming_tool_input_delta(Some(&first), "b");
        assert!(!should_materialize_zcode_streaming_tool_input_preview(
            &second,
            &options(None, Some(1_100), None)
        ));
        assert!(should_materialize_zcode_streaming_tool_input_preview(
            &second,
            &options(None, Some(2_000), None)
        ));
        assert!(!should_materialize_zcode_streaming_tool_input_preview(
            &second,
            &options(
                Some(ZCodeStreamingToolInputPreviewMode::BackgroundSummary),
                Some(2_000),
                None
            )
        ));
    }

    #[test]
    fn file_tools_preview_once_per_second() {
        for tool_name in ["Write", "Edit"] {
            let mut first = append_zcode_streaming_tool_input_delta(None, r#"{"content":"a"#);
            assert!(should_materialize_zcode_streaming_tool_input_preview(
                &first,
                &options(None, Some(1_000), Some(tool_name))
            ));
            mark_zcode_streaming_tool_input_preview_materialized(&mut first, Some(1_000));
            let second =
                append_zcode_streaming_tool_input_delta(Some(&first), &"b".repeat(9 * 1024));
            assert!(!should_materialize_zcode_streaming_tool_input_preview(
                &second,
                &options(None, Some(1_999), Some(tool_name))
            ));
            assert!(should_materialize_zcode_streaming_tool_input_preview(
                &second,
                &options(None, Some(2_000), Some(tool_name))
            ));
        }
    }

    #[test]
    fn keeps_the_raw_growth_shortcut_for_other_tools() {
        let mut first = append_zcode_streaming_tool_input_delta(None, r#"{"command":"p"#);
        mark_zcode_streaming_tool_input_preview_materialized(&mut first, Some(1_000));
        let second = append_zcode_streaming_tool_input_delta(Some(&first), &"x".repeat(8 * 1024));
        assert!(should_materialize_zcode_streaming_tool_input_preview(
            &second,
            &options(None, Some(1_001), Some("Bash"))
        ));
    }

    #[test]
    fn large_active_inputs_wait_for_the_raw_growth_budget() {
        let mut first = append_zcode_streaming_tool_input_delta(None, &"x".repeat(9 * 1024));
        assert!(should_materialize_zcode_streaming_tool_input_preview(
            &first,
            &options(None, None, None)
        ));
        mark_zcode_streaming_tool_input_preview_materialized(&mut first, Some(1_000));
        let slow = append_zcode_streaming_tool_input_delta(Some(&first), "y");
        assert!(!should_materialize_zcode_streaming_tool_input_preview(
            &slow,
            &options(None, Some(10_000), None)
        ));
        let grown = append_zcode_streaming_tool_input_delta(Some(&first), &"y".repeat(8 * 1024));
        assert!(should_materialize_zcode_streaming_tool_input_preview(
            &grown,
            &options(None, Some(10_000), None)
        ));
    }

    #[test]
    fn trims_dangling_escapes_of_open_strings() {
        let cases = [
            (r#"{"path":"a\u00"#, "a"),
            (r#"{"path":"a\"#, "a"),
            (r#"{"path":"aAb"#, "aAb"),
            (r#"{"path" : "tab\there"}"#, "tab\there"),
        ];
        for (raw, expected) in cases {
            let preview = build_zcode_streaming_tool_input_preview(raw, None);
            assert_eq!(preview.input["path"], json!(expected), "{raw}");
        }
        assert_eq!(
            build_zcode_streaming_tool_input_preview("{\"other\":\"x", None).input,
            json!({})
        );
    }
}
