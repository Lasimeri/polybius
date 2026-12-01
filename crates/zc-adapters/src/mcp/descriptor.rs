//! Port of `apps/zcode-cli/packages/adapters/src/mcp/descriptor.ts`: one entry of a server's
//! `tools/list` as an [`McpToolDescriptor`].

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::mcp_port::{
    MCP_TOOL_META_TIMEOUT_MAX_MS, MCP_TOOL_META_TIMEOUT_MIN_MS, McpToolAnnotations,
    McpToolDescriptor,
};
use zc_json::number::is_js_whitespace;
use zc_shared::mcp_apps::tool_meta::{normalize_mcp_tool_ui_meta, read_mcp_tool_visibility};

/// `normalizeMcpToolDescriptor`.
pub fn normalize_mcp_tool_descriptor(
    server_name: &str,
    tool: &Value,
    timeout_ms: Option<i64>,
    official: bool,
    always_load: Option<bool>,
) -> McpToolDescriptor {
    let empty = Map::new();
    let record = tool.as_object().unwrap_or(&empty);
    let meta = record.get("_meta").cloned().unwrap_or(Value::Null);
    let meta_record = meta.as_object();
    let tool_name = record
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let ui = normalize_mcp_tool_ui_meta(&meta);
    let search_hint = meta_record
        .and_then(|meta| meta.get("anthropic/searchHint"))
        .and_then(Value::as_str)
        .map(collapse_whitespace);
    McpToolDescriptor {
        always_load: Some(
            always_load == Some(true)
                || meta_record.and_then(|meta| meta.get("anthropic/alwaysLoad"))
                    == Some(&Value::Bool(true)),
        ),
        search_hint,
        server_name: server_name.to_string(),
        name: Some(format!(
            "mcp__{}__{}",
            sanitize_mcp_name(server_name),
            sanitize_mcp_name(&tool_name)
        )),
        description: record
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string),
        timeout_ms: read_tool_meta_timeout_ms(&meta).or(timeout_ms),
        input_schema: normalize_input_schema(record.get("inputSchema")),
        output_schema: record
            .get("outputSchema")
            .and_then(Value::as_object)
            .cloned(),
        annotations: normalize_annotations(record.get("annotations")),
        official: official.then_some(true),
        visibility: Some(read_mcp_tool_visibility(&meta)),
        ui,
        tool_name,
    }
}

/// `.replace(/\s+/g, " ").trim()`.
fn collapse_whitespace(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        if is_js_whitespace(c) {
            if !in_space {
                collapsed.push(' ');
            }
            in_space = true;
        } else {
            collapsed.push(c);
            in_space = false;
        }
    }
    collapsed.trim_matches(' ').to_string()
}

/// `readToolMetaTimeoutMs`: a finite `_meta.timeoutMs` of at least 1,000, floored and capped at
/// 30 minutes.
fn read_tool_meta_timeout_ms(meta: &Value) -> Option<i64> {
    let value = meta.get("timeoutMs")?.as_f64()?;
    if !value.is_finite() || value < MCP_TOOL_META_TIMEOUT_MIN_MS as f64 {
        return None;
    }
    Some((value.floor() as i64).min(MCP_TOOL_META_TIMEOUT_MAX_MS))
}

/// `normalizeInputSchema`: an object schema with `type: "object"` and object `properties`;
/// none accepts any object.
fn normalize_input_schema(schema: Option<&Value>) -> Map<String, Value> {
    let Some(schema) = schema.and_then(Value::as_object) else {
        return json!({"type": "object", "properties": {}, "additionalProperties": true})
            .as_object()
            .cloned()
            .unwrap_or_default();
    };
    let mut normalized = schema.clone();
    normalized.insert("type".into(), Value::from("object"));
    if !matches!(schema.get("properties"), Some(Value::Object(_))) {
        normalized.insert("properties".into(), Value::Object(Map::new()));
    }
    normalized
}

/// `normalizeAnnotations`: the four boolean hints of an object.
fn normalize_annotations(value: Option<&Value>) -> Option<McpToolAnnotations> {
    let record = value?.as_object()?;
    let hint = |key: &str| record.get(key).and_then(Value::as_bool);
    Some(McpToolAnnotations {
        read_only_hint: hint("readOnlyHint"),
        destructive_hint: hint("destructiveHint"),
        idempotent_hint: hint("idempotentHint"),
        open_world_hint: hint("openWorldHint"),
    })
}

/// `sanitizeMcpName` (the rule of zc-core's `toModelVisibleMcpNamePart`, kept twice as in the
/// TypeScript): every UTF-16 unit outside `[a-zA-Z0-9_-]` becomes `_`, runs of `_` collapse,
/// empty is `unknown`.
fn sanitize_mcp_name(name: &str) -> String {
    let mut sanitized = String::with_capacity(name.len());
    for unit in name.encode_utf16() {
        let next = u8::try_from(unit)
            .ok()
            .filter(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
            .map_or('_', char::from);
        if next == '_' && sanitized.ends_with('_') {
            continue;
        }
        sanitized.push(next);
    }
    if sanitized.is_empty() {
        "unknown".to_string()
    } else {
        sanitized
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_list_entries_become_descriptors() {
        let tool = json!({
            "name": "make.image",
            "description": "Returns a PNG.",
            "inputSchema": {"type": "wrong", "properties": [1], "required": []},
            "annotations": {"readOnlyHint": true, "destructiveHint": "yes"},
            "_meta": {"timeoutMs": 2500.7, "anthropic/searchHint": "  find\n\tthings  ", "anthropic/alwaysLoad": true},
        });
        let descriptor = normalize_mcp_tool_descriptor("stand-in", &tool, Some(9_000), false, None);
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&descriptor).expect("json")),
            r#"{"alwaysLoad":true,"searchHint":"find things","serverName":"stand-in","toolName":"make.image","name":"mcp__stand-in__make_image","description":"Returns a PNG.","timeoutMs":2500,"inputSchema":{"type":"object","properties":{},"required":[]},"annotations":{"readOnlyHint":true},"visibility":["model","app"]}"#
        );
        let bare = normalize_mcp_tool_descriptor("s", &json!({}), Some(1_200), true, Some(true));
        assert_eq!(bare.tool_name, "unknown");
        assert_eq!(bare.timeout_ms, Some(1_200));
        assert_eq!(bare.official, Some(true));
        assert_eq!(bare.always_load, Some(true));
        assert_eq!(
            Value::Object(bare.input_schema),
            json!({"type": "object", "properties": {}, "additionalProperties": true})
        );
        let short = normalize_mcp_tool_descriptor(
            "s",
            &json!({"name": "t", "_meta": {"timeoutMs": 999}}),
            None,
            false,
            None,
        );
        assert_eq!(short.timeout_ms, None);
        let long = normalize_mcp_tool_descriptor(
            "s",
            &json!({"name": "t", "_meta": {"timeoutMs": 9e9}}),
            None,
            false,
            None,
        );
        assert_eq!(long.timeout_ms, Some(MCP_TOOL_META_TIMEOUT_MAX_MS));
    }
}
