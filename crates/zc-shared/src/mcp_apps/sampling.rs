//! Port of `packages/shared/src/mcp-apps/sampling.ts`: the sampling boundary of MCP Apps
//! (`sampling/createMessage` from a page).
//!
//! The content of a message is one block or a non-empty list of blocks
//! ([`McpAppsSamplingContent`], untagged); blocks dispatch on `type`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::schema::{
    array, discriminated_union, enum_, literal, number, object, record, string, union, unknown,
};
use zc_schema::{IssueSpec, Schema};

use super::contract::{MCP_APPS_IMAGE_MAX_BYTES, MCP_APPS_IMAGE_MIME_TYPES};
use crate::zcode_task_types_core::{js_number_opt, literal_tag, tagged_union};

/// How long a sampling request may take.
pub const MCP_APPS_SAMPLING_TIMEOUT_MS: u64 = 60_000;
/// How long the transport waits for a sampling answer.
pub const MCP_APPS_SAMPLING_TRANSPORT_TIMEOUT_MS: u64 = 65_000;
/// The largest sampling payload, in bytes.
pub const MCP_APPS_SAMPLING_MAX_BYTES: usize = 8 * 1024 * 1024;
/// The most content blocks (and messages) of one request.
pub const MCP_APPS_SAMPLING_MAX_BLOCKS: usize = 64;
/// The most concurrent sampling requests per session.
pub const MCP_APPS_SAMPLING_MAX_PER_SESSION: usize = 4;
/// The most concurrent sampling requests per agent.
pub const MCP_APPS_SAMPLING_MAX_PER_AGENT: usize = 8;
/// The most tracked sampling operations.
pub const MCP_APPS_SAMPLING_MAX_OPERATIONS: usize = 4096;

fn annotations() -> Schema {
    object([
        ("audience", array(enum_(&["user", "assistant"])).optional()),
        ("priority", number().min(0).max(1).optional()),
        ("lastModified", string().optional()),
    ])
    .strict()
    .optional()
}

/// `/^[A-Za-z0-9+/]*={0,2}$/`.
fn is_base64_text(data: &str) -> bool {
    let body = data.trim_end_matches('=');
    data.len() - body.len() <= 2
        && body
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/')
}

fn decoded_bytes(data: &str) -> f64 {
    let padding = if data.ends_with("==") {
        2.0
    } else if data.ends_with('=') {
        1.0
    } else {
        0.0
    };
    zc_json::utf16::len(data) as f64 * 3.0 / 4.0 - padding
}

fn sampling_block_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            object([
                ("type", literal("text")),
                ("text", string().max(MCP_APPS_SAMPLING_MAX_BYTES)),
                ("annotations", annotations()),
                ("_meta", record(string(), unknown()).optional()),
            ])
            .strict(),
            object([
                ("type", literal("image")),
                ("mimeType", enum_(&MCP_APPS_IMAGE_MIME_TYPES)),
                (
                    "data",
                    string()
                        .min(1)
                        .max(MCP_APPS_IMAGE_MAX_BYTES.div_ceil(3) * 4)
                        // Repeated four-character groups exhaust V8's regex stack on MiB-sized
                        // images; a flat character check stays linear.
                        .refine(
                            |data| {
                                data.as_str().is_some_and(|data| {
                                    zc_json::utf16::len(data).is_multiple_of(4)
                                        && is_base64_text(data)
                                })
                            },
                            None::<&str>,
                        )
                        .refine(
                            |data| {
                                data.as_str().is_some_and(|data| {
                                    decoded_bytes(data) <= MCP_APPS_IMAGE_MAX_BYTES as f64
                                })
                            },
                            None::<&str>,
                        ),
                ),
                ("annotations", annotations()),
                ("_meta", record(string(), unknown()).optional()),
            ])
            .strict(),
        ],
    )
}

fn priority() -> Schema {
    number().min(0).max(1).optional()
}

/// Only the official subset the host really implements is open; tools / audio / model
/// configuration fields are never silently stripped.
pub fn mcp_apps_sampling_params_schema() -> Schema {
    object([
        (
            "messages",
            array(
                object([
                    ("role", enum_(&["user", "assistant"])),
                    (
                        "content",
                        union(vec![
                            sampling_block_schema(),
                            array(sampling_block_schema())
                                .min(1)
                                .max(MCP_APPS_SAMPLING_MAX_BLOCKS),
                        ]),
                    ),
                ])
                .strict(),
            )
            .min(1)
            .max(MCP_APPS_SAMPLING_MAX_BLOCKS),
        ),
        (
            "systemPrompt",
            string().max(MCP_APPS_SAMPLING_MAX_BYTES).optional(),
        ),
        ("maxTokens", number().int().positive().safe()),
        ("includeContext", literal("none").optional()),
        (
            "modelPreferences",
            object([
                (
                    "hints",
                    array(object([("name", string().max(256).optional())]).strict())
                        .max(16)
                        .optional(),
                ),
                ("costPriority", priority()),
                ("speedPriority", priority()),
                ("intelligencePriority", priority()),
            ])
            .strict()
            .optional(),
        ),
        ("metadata", record(string(), unknown()).optional()),
        ("_meta", record(string(), unknown()).optional()),
    ])
    .strict()
    .super_refine(|params, ctx| {
        let blocks: Vec<&Value> = params
            .get("messages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|message| match message.get("content") {
                Some(Value::Array(items)) => items.iter().collect::<Vec<_>>(),
                Some(content) => vec![content],
                None => Vec::new(),
            })
            .collect();
        let mut bytes = params
            .get("systemPrompt")
            .and_then(Value::as_str)
            .map_or(0.0, |text| text.len() as f64);
        for block in &blocks {
            bytes += if block.get("type").and_then(Value::as_str) == Some("image") {
                decoded_bytes(block.get("data").and_then(Value::as_str).unwrap_or(""))
            } else {
                block
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .len() as f64
            };
        }
        // metadata is not forwarded to the provider but still counts toward the boundary
        // budget, so arbitrary extension fields cannot bypass the payload limit.
        let mut budget = Map::new();
        for key in ["metadata", "_meta"] {
            if let Some(value) = params.get(key) {
                budget.insert(key.to_owned(), value.clone());
            }
        }
        let block_metadata: Vec<Value> = blocks
            .iter()
            .map(|block| {
                let mut entry = Map::new();
                for key in ["_meta", "annotations"] {
                    if let Some(value) = block.get(key) {
                        entry.insert(key.to_owned(), value.clone());
                    }
                }
                Value::Object(entry)
            })
            .collect();
        budget.insert("blockMetadata".to_owned(), Value::Array(block_metadata));
        let metadata_bytes = zc_json::stringify::to_string(&Value::Object(budget)).len() as f64;
        if blocks.len() > MCP_APPS_SAMPLING_MAX_BLOCKS
            || bytes + metadata_bytes > MCP_APPS_SAMPLING_MAX_BYTES as f64
        {
            ctx.add_issue(IssueSpec::custom("Sampling content exceeds host limits"));
        }
    })
}

/// The answer of a sampling request.
pub fn mcp_apps_sampling_result_schema() -> Schema {
    object([
        ("role", literal("assistant")),
        ("model", string().min(1)),
        (
            "content",
            object([
                ("type", literal("text")),
                ("text", string().max(MCP_APPS_SAMPLING_MAX_BYTES)),
            ])
            .strict(),
        ),
        ("stopReason", string().min(1)),
    ])
    .strict()
}

/// A participant of a sampling conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpAppsSamplingRole {
    /// `"user"`
    User,
    /// `"assistant"`
    Assistant,
}

/// The annotations of a block.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpAppsSamplingAnnotations {
    /// Who the block is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<Vec<McpAppsSamplingRole>>,
    /// The priority, 0 to 1.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub priority: Option<f64>,
    /// When the content was last modified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
}

literal_tag!(
    /// The tag of [`McpAppsSamplingTextBlock`].
    McpAppsSamplingTextType => "text"
);
literal_tag!(
    /// The tag of [`McpAppsSamplingImageBlock`].
    McpAppsSamplingImageType => "image"
);

/// A text block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpAppsSamplingTextBlock {
    /// Always `"text"`.
    #[serde(rename = "type")]
    pub type_: McpAppsSamplingTextType,
    /// The text.
    pub text: String,
    /// The annotations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<McpAppsSamplingAnnotations>,
    /// The `_meta` record.
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

/// An image block (base64 data).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpAppsSamplingImageBlock {
    /// Always `"image"`.
    #[serde(rename = "type")]
    pub type_: McpAppsSamplingImageType,
    /// The image MIME type (one of `MCP_APPS_IMAGE_MIME_TYPES`).
    pub mime_type: String,
    /// The base64 data.
    pub data: String,
    /// The annotations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<McpAppsSamplingAnnotations>,
    /// The `_meta` record.
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

tagged_union!(
    /// A content block.
    pub enum McpAppsSamplingBlock("type") {
        /// Text.
        Text(McpAppsSamplingTextBlock) = "text",
        /// An image.
        Image(McpAppsSamplingImageBlock) = "image",
    }
);

/// The content of a message: one block or a list of blocks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum McpAppsSamplingContent {
    /// One block.
    Block(McpAppsSamplingBlock),
    /// Several blocks.
    Blocks(Vec<McpAppsSamplingBlock>),
}

/// A message of a sampling request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpAppsSamplingMessage {
    /// Who speaks.
    pub role: McpAppsSamplingRole,
    /// The content.
    pub content: McpAppsSamplingContent,
}

/// A model hint.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpAppsSamplingModelHint {
    /// The model name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// The advisory model preferences.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpAppsSamplingModelPreferences {
    /// The model hints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hints: Option<Vec<McpAppsSamplingModelHint>>,
    /// The cost priority.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub cost_priority: Option<f64>,
    /// The speed priority.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub speed_priority: Option<f64>,
    /// The intelligence priority.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub intelligence_priority: Option<f64>,
}

literal_tag!(
    /// The only context inclusion a page may request.
    McpAppsSamplingIncludeContext => "none"
);

/// The type of [`mcp_apps_sampling_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpAppsSamplingParams {
    /// The messages.
    pub messages: Vec<McpAppsSamplingMessage>,
    /// The system prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
    /// The most tokens to produce.
    pub max_tokens: u64,
    /// Always `"none"` when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_context: Option<McpAppsSamplingIncludeContext>,
    /// The model preferences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_preferences: Option<McpAppsSamplingModelPreferences>,
    /// Request metadata (not forwarded).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
    /// The `_meta` record.
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

literal_tag!(
    /// The role of a sampling result.
    McpAppsSamplingResultRole => "assistant"
);

/// The text content of a sampling result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpAppsSamplingResultContent {
    /// Always `"text"`.
    #[serde(rename = "type")]
    pub type_: McpAppsSamplingTextType,
    /// The text.
    pub text: String,
}

/// The type of [`mcp_apps_sampling_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpAppsSamplingResult {
    /// Always `"assistant"`.
    pub role: McpAppsSamplingResultRole,
    /// The model that answered.
    pub model: String,
    /// The text.
    pub content: McpAppsSamplingResultContent,
    /// Why generation stopped.
    pub stop_reason: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn base() -> Value {
        json!({"messages": [{"role": "user", "content": {"type": "text",
            "text": "Explain fractions"}}], "maxTokens": 200})
    }

    fn with(extra: Value) -> Value {
        let mut value = base();
        for (key, field) in extra.as_object().expect("object") {
            value[key] = field.clone();
        }
        value
    }

    // From src/mcp-apps/sampling.test.ts.
    #[test]
    fn accepts_text_and_image_messages_and_hints() {
        let schema = mcp_apps_sampling_params_schema();
        let parsed = schema
            .parse(&with(
                json!({"modelPreferences": {"hints": [{"name": "other-model"}]}}),
            ))
            .expect("accepted");
        let typed: McpAppsSamplingParams =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        assert!(
            schema
                .safe_parse(&with(json!({"messages": [{"role": "user",
                "content": [{"type": "image", "mimeType": "image/png", "data": "AQ=="}]}]})))
                .success
        );
    }

    #[test]
    fn rejects_unsupported_input() {
        let schema = mcp_apps_sampling_params_schema();
        for extra in [
            json!({"tools": []}),
            json!({"includeContext": "allServers"}),
            json!({"temperature": 0}),
            json!({"stopSequences": []}),
            json!({"providerId": "injected"}),
            json!({"maxTokens": 0}),
        ] {
            assert!(!schema.safe_parse(&with(extra.clone())).success, "{extra}");
        }
        for content in [
            json!({"type": "audio", "data": "AQ==", "mimeType": "audio/wav"}),
            json!({"type": "resource_link", "uri": "file:///secret"}),
            json!({"type": "image", "mimeType": "image/png", "data": "invalid!"}),
            json!({"type": "image", "mimeType": "image/svg+xml", "data": "AQ=="}),
        ] {
            let value = with(json!({"messages": [{"role": "user", "content": content.clone()}]}));
            assert!(!schema.safe_parse(&value).success, "{content}");
        }
    }

    #[test]
    fn bounds_blocks_text_metadata_and_image_bytes() {
        let schema = mcp_apps_sampling_params_schema();
        let blocks: Vec<Value> = (0..65)
            .map(|_| json!({"type": "text", "text": "x"}))
            .collect();
        assert!(
            !schema
                .safe_parse(&with(
                    json!({"messages": [{"role": "user", "content": blocks}]})
                ))
                .success
        );
        let wide = "\u{6570}".repeat(3 * 1024 * 1024);
        assert!(
            !schema
                .safe_parse(&with(json!({"messages": [{"role": "user",
                "content": {"type": "text", "text": wide}}]})))
                .success
        );
        assert!(
            !schema
                .safe_parse(&with(
                    json!({"metadata": {"payload": "x".repeat(8 * 1024 * 1024)}})
                ))
                .success
        );
        let data = zc_libs::codec::base64_encode(&vec![0u8; 4 * 1024 * 1024]);
        assert!(
            schema
                .safe_parse(&with(json!({"messages": [{"role": "user",
                "content": {"type": "image", "mimeType": "image/png", "data": data.clone()}}]})))
                .success
        );
        assert!(
            !schema
                .safe_parse(&with(json!({"messages": [{"role": "user",
                "content": {"type": "image", "mimeType": "image/png",
                    "data": format!("{data}AAAA")}}]})))
                .success
        );
    }

    #[test]
    fn result_round_trips() {
        let value = json!({"role": "assistant", "model": "m",
            "content": {"type": "text", "text": "hi"}, "stopReason": "endTurn"});
        let parsed = mcp_apps_sampling_result_schema()
            .parse(&value)
            .expect("accepted");
        let typed: McpAppsSamplingResult = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
    }
}
