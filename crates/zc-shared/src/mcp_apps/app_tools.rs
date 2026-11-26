//! Port of `packages/shared/src/mcp-apps/appTools.ts`: App-Provided Tools of MCP Apps.
//!
//! App-Provided Tools (the "App-Provided Tools" part of the MCP Apps specification): after a
//! page declares the `tools` capability in `ui/initialize`, the host discovers its tools with
//! `tools/list` and registers them with the agent for the model; a model call reaches the
//! renderer through the "instance mailbox" (the live-only projection delta
//! `pluginUi.appToolCall`, delivered by scopeId + generation), the page runs `tools/call` and
//! returns the result. This file only holds limits, descriptor normalization and model-side
//! naming: pure domain, no I/O.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_schema::Schema;
use zc_schema::schema::{array, boolean, object, record, strict_object, string, unknown};

/// The most tools one page instance registers (the recommended value of the specification).
pub const MCP_APPS_APP_TOOLS_MAX_PER_INSTANCE: usize = 50;
/// The longest tool name.
pub const MCP_APPS_APP_TOOL_NAME_MAX_CHARS: usize = 128;
/// The longest tool title.
pub const MCP_APPS_APP_TOOL_TITLE_MAX_CHARS: usize = 256;
/// The longest tool description.
pub const MCP_APPS_APP_TOOL_DESCRIPTION_MAX_CHARS: usize = 4096;
/// The largest serialized inputSchema / outputSchema (UTF-8 bytes).
pub const MCP_APPS_APP_TOOL_SCHEMA_MAX_BYTES: usize = 64 * 1024;
/// How long the renderer has to claim a pending call; after that the page counts as not running
/// (mailbox deliveries are not resent).
pub const MCP_APPS_APP_TOOL_CLAIM_TIMEOUT_MS: u64 = 5_000;
/// How long the page has to run `tools/call` after claiming (the recommended value).
pub const MCP_APPS_APP_TOOL_CALL_TIMEOUT_MS: u64 = 30_000;
/// The largest serialized result (the recommended value).
pub const MCP_APPS_APP_TOOL_RESULT_MAX_BYTES: usize = 10 * 1024 * 1024;
/// The largest model call arguments before they enter the mailbox; larger calls end with an
/// error and are not delivered.
pub const MCP_APPS_APP_TOOL_ARGUMENTS_MAX_BYTES: usize = 1024 * 1024;
/// The shortest interval between re-registrations triggered by `list_changed`.
pub const MCP_APPS_APP_TOOLS_REFRESH_INTERVAL_MS: u64 = 1_000;
/// The longest error message.
pub const MCP_APPS_APP_TOOL_ERROR_MESSAGE_MAX_CHARS: usize = 4096;
/// The longest call id.
pub const MCP_APPS_APP_TOOL_CALL_ID_MAX_CHARS: usize = 128;
/// The model-side name prefix: never collides with the `mcp__` of server tools.
pub const MCP_APPS_APP_TOOL_MODEL_NAME_PREFIX: &str = "app__";

/// The same cleaning rule as the agent's MCP tool names: anything outside `[A-Za-z0-9_-]`
/// becomes `_`, and runs of underscores collapse.
pub fn sanitize_mcp_apps_model_name_part(name: &str) -> String {
    let mut sanitized = String::with_capacity(name.len());
    for c in name.chars() {
        let c = if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            c
        } else {
            '_'
        };
        if c == '_' && sanitized.ends_with('_') {
            continue;
        }
        sanitized.push(c);
    }
    if sanitized.is_empty() {
        "unknown".to_owned()
    } else {
        sanitized
    }
}

/// The model-side name `app__<server>__<tool>`.
pub fn build_mcp_apps_app_tool_model_name(server_name: &str, tool_name: &str) -> String {
    format!(
        "{MCP_APPS_APP_TOOL_MODEL_NAME_PREFIX}{}__{}",
        sanitize_mcp_apps_model_name_part(server_name),
        sanitize_mcp_apps_model_name_part(tool_name)
    )
}

fn object_schema_schema() -> Schema {
    record(string(), unknown())
        .refine(
            |value| value.get("type").and_then(Value::as_str) == Some("object"),
            "schema type must be object",
        )
        .refine(
            |value| {
                zc_json::stringify::to_string(value).len() <= MCP_APPS_APP_TOOL_SCHEMA_MAX_BYTES
            },
            "schema is too large",
        )
}

/// The schema of [`McpAppsAppToolAnnotations`].
pub fn mcp_apps_app_tool_annotations_schema() -> Schema {
    strict_object([
        (
            "title",
            string().max(MCP_APPS_APP_TOOL_TITLE_MAX_CHARS).optional(),
        ),
        ("readOnlyHint", boolean().optional()),
        ("destructiveHint", boolean().optional()),
        ("idempotentHint", boolean().optional()),
        ("openWorldHint", boolean().optional()),
    ])
}

/// Tool annotations.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpAppsAppToolAnnotations {
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The tool only reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    /// The tool may destroy data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    /// Repeated calls have no extra effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    /// The tool reaches outside systems.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

/// The schema of [`McpAppsAppToolDescriptor`].
pub fn mcp_apps_app_tool_descriptor_schema() -> Schema {
    strict_object([
        (
            "name",
            string().min(1).max(MCP_APPS_APP_TOOL_NAME_MAX_CHARS),
        ),
        (
            "title",
            string().max(MCP_APPS_APP_TOOL_TITLE_MAX_CHARS).optional(),
        ),
        (
            "description",
            string()
                .max(MCP_APPS_APP_TOOL_DESCRIPTION_MAX_CHARS)
                .optional(),
        ),
        ("inputSchema", object_schema_schema()),
        ("outputSchema", object_schema_schema().optional()),
        (
            "annotations",
            mcp_apps_app_tool_annotations_schema().optional(),
        ),
    ])
}

/// A tool a page provides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpAppsAppToolDescriptor {
    /// The tool name.
    pub name: String,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The JSON Schema of the input (an object schema).
    pub input_schema: Map<String, Value>,
    /// The JSON Schema of the output (an object schema).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Map<String, Value>>,
    /// The annotations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<McpAppsAppToolAnnotations>,
}

const ANNOTATION_BOOLEAN_KEYS: [&str; 4] = [
    "readOnlyHint",
    "destructiveHint",
    "idempotentHint",
    "openWorldHint",
];

/// A tool [`normalize_mcp_apps_app_tools`] skipped, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAppsAppToolSkipped {
    /// The tool name, when it had one.
    pub name: Option<String>,
    /// `"limit"`, `"invalid"`, `"duplicate"` or the message of the first schema issue.
    pub reason: String,
}

/// The result of [`normalize_mcp_apps_app_tools`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizedMcpAppsAppTools {
    /// The accepted descriptors.
    pub tools: Vec<McpAppsAppToolDescriptor>,
    /// The skipped tools.
    pub skipped: Vec<McpAppsAppToolSkipped>,
}

/// For the renderer: narrows the result of a page's `tools/list` to registrable descriptors.
/// Invalid entries are skipped (one bad entry does not fail the whole registration); beyond 50
/// only the first 50 are taken; the skipped names and reasons are returned for logs.
pub fn normalize_mcp_apps_app_tools(tools: &[Value]) -> NormalizedMcpAppsAppTools {
    let mut accepted: Vec<McpAppsAppToolDescriptor> = Vec::new();
    let mut skipped: Vec<McpAppsAppToolSkipped> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let schema = mcp_apps_app_tool_descriptor_schema();
    for raw in tools {
        let record = raw.as_object();
        let name = record
            .and_then(|record| record.get("name"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        if accepted.len() >= MCP_APPS_APP_TOOLS_MAX_PER_INSTANCE {
            skipped.push(McpAppsAppToolSkipped {
                name,
                reason: "limit".to_owned(),
            });
            continue;
        }
        let (Some(record), Some(name)) = (record, name.clone()) else {
            skipped.push(McpAppsAppToolSkipped {
                name,
                reason: "invalid".to_owned(),
            });
            continue;
        };
        if seen.contains(&name) {
            skipped.push(McpAppsAppToolSkipped {
                name: Some(name),
                reason: "duplicate".to_owned(),
            });
            continue;
        }
        let raw_annotations = record.get("annotations").and_then(Value::as_object);
        let mut annotations = Map::new();
        if let Some(title) = raw_annotations
            .and_then(|a| a.get("title"))
            .filter(|title| title.is_string())
        {
            annotations.insert("title".to_owned(), title.clone());
        }
        for key in ANNOTATION_BOOLEAN_KEYS {
            if let Some(flag) = raw_annotations
                .and_then(|a| a.get(key))
                .filter(|flag| flag.is_boolean())
            {
                annotations.insert(key.to_owned(), flag.clone());
            }
        }
        let mut candidate = Map::new();
        candidate.insert("name".to_owned(), Value::String(name.clone()));
        for key in ["title", "description"] {
            if let Some(text) = record.get(key).filter(|text| text.is_string()) {
                candidate.insert(key.to_owned(), text.clone());
            }
        }
        if let Some(input_schema) = record.get("inputSchema") {
            candidate.insert("inputSchema".to_owned(), input_schema.clone());
        }
        if let Some(output_schema) = record.get("outputSchema") {
            candidate.insert("outputSchema".to_owned(), output_schema.clone());
        }
        if !annotations.is_empty() {
            candidate.insert("annotations".to_owned(), Value::Object(annotations));
        }
        let parsed = schema.safe_parse(&Value::Object(candidate));
        let descriptor = parsed
            .data
            .and_then(|data| serde_json::from_value::<McpAppsAppToolDescriptor>(data).ok());
        match descriptor {
            Some(descriptor) => {
                seen.push(name);
                accepted.push(descriptor);
            }
            None => skipped.push(McpAppsAppToolSkipped {
                name: Some(name),
                reason: parsed
                    .error
                    .and_then(|error| error.issues.first().map(|issue| issue.message.clone()))
                    .unwrap_or_else(|| "invalid".to_owned()),
            }),
        }
    }
    NormalizedMcpAppsAppTools {
        tools: accepted,
        skipped,
    }
}

/// The result of a page's `tools/call` (the MCP CallToolResult shape, loose field set: content
/// items are kept as they are).
pub fn mcp_apps_app_tool_call_result_schema() -> Schema {
    object([
        ("content", array(record(string(), unknown()))),
        ("structuredContent", unknown().optional()),
        ("isError", boolean().optional()),
        ("_meta", record(string(), unknown()).optional()),
    ])
}

/// The type of [`mcp_apps_app_tool_call_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppsAppToolCallResult {
    /// The content items.
    pub content: Vec<Map<String, Value>>,
    /// The structured content.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub structured_content: Maybe<Value>,
    /// Whether the call failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    /// The `_meta` record.
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

/// One pending call in the mailbox, delivered to the single instance by (scopeId, generation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppsAppToolCallRequest {
    /// Whether the call shows as activity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<bool>,
    /// Whether the call was cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    /// The call id.
    pub call_id: String,
    /// The tool.
    pub tool_name: String,
    /// The arguments.
    pub arguments: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn model_names_are_sanitized() {
        assert_eq!(sanitize_mcp_apps_model_name_part("a b..c"), "a_b_c");
        assert_eq!(sanitize_mcp_apps_model_name_part("__x"), "_x");
        assert_eq!(sanitize_mcp_apps_model_name_part(""), "unknown");
        assert_eq!(
            build_mcp_apps_app_tool_model_name("my server", "do/it"),
            "app__my_server__do_it"
        );
    }

    #[test]
    fn normalizes_tool_lists() {
        let tools = vec![
            json!({"name": "ok", "title": 3, "inputSchema": {"type": "object"},
                "annotations": {"readOnlyHint": true, "bogus": 1, "title": "T"}, "extra": 1}),
            json!({"name": "ok", "inputSchema": {"type": "object"}}),
            json!({"inputSchema": {"type": "object"}}),
            json!({"name": "bad", "inputSchema": {"type": "string"}}),
            json!("nope"),
        ];
        let normalized = normalize_mcp_apps_app_tools(&tools);
        assert_eq!(normalized.tools.len(), 1);
        assert_eq!(
            serde_json::to_value(&normalized.tools[0]).expect("serializes"),
            json!({"name": "ok", "inputSchema": {"type": "object"},
                "annotations": {"title": "T", "readOnlyHint": true}})
        );
        let reasons: Vec<(Option<&str>, &str)> = normalized
            .skipped
            .iter()
            .map(|s| (s.name.as_deref(), s.reason.as_str()))
            .collect();
        assert_eq!(
            reasons,
            vec![
                (Some("ok"), "duplicate"),
                (None, "invalid"),
                (Some("bad"), "schema type must be object"),
                (None, "invalid"),
            ]
        );
    }

    #[test]
    fn caps_at_fifty_tools() {
        let tools: Vec<Value> = (0..52)
            .map(|i| json!({"name": format!("t{i}"), "inputSchema": {"type": "object"}}))
            .collect();
        let normalized = normalize_mcp_apps_app_tools(&tools);
        assert_eq!(normalized.tools.len(), 50);
        assert_eq!(normalized.skipped.len(), 2);
        assert!(normalized.skipped.iter().all(|s| s.reason == "limit"));
    }

    #[test]
    fn call_result_round_trips() {
        let value = json!({"content": [{"type": "text", "text": "x"}], "structuredContent": null,
            "_meta": {"k": 1}});
        let parsed = mcp_apps_app_tool_call_result_schema()
            .parse(&value)
            .expect("accepted");
        let typed: McpAppsAppToolCallResult = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.structured_content, Maybe::Null);
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
    }
}
