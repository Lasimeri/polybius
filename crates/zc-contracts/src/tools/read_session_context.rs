//! Port of `apps/zcode-cli/packages/contracts/src/tools/read-session-context.ts`: the
//! ReadSessionContext tool, which retrieves context from another (or the current) session.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; the enums are Rust
//! enums.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_regex::JsRegex;
use zc_schema::{Schema, array, boolean, enum_, number, object, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const READ_SESSION_CONTEXT_TOOL_NAME: &str = "ReadSessionContext";
/// The default token budget.
pub const READ_SESSION_CONTEXT_DEFAULT_MAX_TOKENS: i64 = 6000;
/// The largest token budget.
pub const READ_SESSION_CONTEXT_MAX_TOKENS: i64 = 12000;

// The minimal JSON Schema validator does not check patterns; a union of strings would match
// `current` in both oneOf branches and wrongly refuse it. One string pattern is used, and the
// runtime schema keeps checking the identity format strictly.
static SESSION_ID_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^(?:current|sess_[A-Za-z0-9._-]+)$", "").expect("the session id pattern is valid")
});

/// `ReadSessionContextStrategySchema`.
pub fn read_session_context_strategy_schema() -> Schema {
    enum_(&["relevant", "handoff", "topic"])
}

/// The retrieval strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReadSessionContextStrategy {
    /// `"relevant"`
    #[serde(rename = "relevant")]
    Relevant,
    /// `"handoff"`
    #[serde(rename = "handoff")]
    Handoff,
    /// `"topic"`
    #[serde(rename = "topic")]
    Topic,
}

/// The input of ReadSessionContext.
pub fn read_session_context_input_schema() -> Schema {
    object([
        (
            "sessionId",
            string()
                .regex(SESSION_ID_PATTERN.clone())
                .with_message("Session id must be current or use the sess_* format.")
                .optional()
                .default_("current")
                .describe(
                    "For topic strategy omit this field to use the current task. Other strategies require an explicit sess_* target.",
                ),
        ),
        (
            "query",
            string().min(1).max(4000).describe(
                "Focused natural-language description of the context needed from the target session.",
            ),
        ),
        (
            "strategy",
            read_session_context_strategy_schema()
                .optional()
                .default_("relevant")
                .describe(
                    "Use relevant for focused session retrieval, handoff for a continuation summary, or topic for original archived discussion in the current session.",
                ),
        ),
        (
            "cursor",
            number()
                .int()
                .nonnegative()
                .optional()
                .describe("Topic archive page offset returned by the previous call."),
        ),
        (
            "attachment",
            object([
                (
                    "inputId",
                    string().min(1).max(256).optional().describe(
                        "Snapshot inputId from the topic history file; selects only an admitted input in this task.",
                    ),
                ),
                ("messageId", string().min(1).max(256)),
                ("index", number().int().nonnegative().optional()),
            ])
            .strict()
            .optional()
            .describe(
                "With topic strategy, download an archived message attachment to a managed local file. Index selects a resource in rich text, starting at zero.",
            ),
        ),
        (
            "maxTokens",
            number()
                .int()
                .positive()
                .max(READ_SESSION_CONTEXT_MAX_TOKENS)
                .optional()
                .describe("Approximate maximum tokens to return to the model."),
        ),
    ])
    .strict()
    .refine(
        |value| {
            value.get("sessionId").and_then(Value::as_str) != Some("current")
                || value.get("strategy").and_then(Value::as_str) == Some("topic")
        },
        "Non-topic strategies require an explicit session id",
    )
    .refine(
        |value| {
            value.get("attachment").is_none_or(Value::is_null)
                || value.get("strategy").and_then(Value::as_str) == Some("topic")
        },
        "Attachments require topic strategy",
    )
}

/// An archived attachment to download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadSessionContextAttachment {
    /// The snapshot input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// The message.
    pub message_id: String,
    /// The resource index in rich text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
}

/// The type inferred from [`read_session_context_input_schema`] (with the defaults applied).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadSessionContextInput {
    /// The target session (`current` or `sess_*`).
    pub session_id: String,
    /// What context is needed.
    pub query: String,
    /// The strategy.
    pub strategy: ReadSessionContextStrategy,
    /// The topic archive page offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<i64>,
    /// An attachment to download.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<ReadSessionContextAttachment>,
    /// The token budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<i64>,
}

/// `ReadSessionContextInputJsonSchema`.
pub fn read_session_context_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&read_session_context_input_schema())
}

/// One message a result refers to.
pub fn read_session_context_reference_schema() -> Schema {
    object([
        ("messageId", string()),
        ("partId", string().optional()),
        ("index", number().int().nonnegative().optional()),
        ("role", enum_(&["user", "assistant"]).optional()),
        ("reason", string().optional()),
    ])
    .strict()
}

/// The role of a referenced message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReadSessionContextRole {
    /// `"user"`
    #[serde(rename = "user")]
    User,
    /// `"assistant"`
    #[serde(rename = "assistant")]
    Assistant,
}

/// The type inferred from [`read_session_context_reference_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadSessionContextReference {
    /// The message.
    pub message_id: String,
    /// The part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_id: Option<String>,
    /// The resource index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
    /// The role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<ReadSessionContextRole>,
    /// Why it was selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// How a retrieval ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReadSessionContextStatus {
    /// `"success"`
    #[serde(rename = "success")]
    Success,
    /// `"not_found"`
    #[serde(rename = "not_found")]
    NotFound,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
}

/// Where the content came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReadSessionContextSource {
    /// `"lite"`
    #[serde(rename = "lite")]
    Lite,
    /// `"local"`
    #[serde(rename = "local")]
    Local,
    /// `"fallback"`
    #[serde(rename = "fallback")]
    Fallback,
    /// `"none"`
    #[serde(rename = "none")]
    None,
}

/// The output of ReadSessionContext.
pub fn read_session_context_output_schema() -> Schema {
    object([
        ("status", enum_(&["success", "not_found", "failed"])),
        ("sessionId", string()),
        ("title", string().optional()),
        ("directory", string().optional()),
        ("path", string().optional()),
        ("strategy", read_session_context_strategy_schema()),
        ("query", string()),
        ("source", enum_(&["lite", "local", "fallback", "none"])),
        ("content", string()),
        ("messageCount", number().int().nonnegative()),
        (
            "selectedMessageCount",
            number().int().nonnegative().optional(),
        ),
        ("truncated", boolean()),
        ("error", string().optional()),
        ("nextCursor", number().int().nonnegative().optional()),
        (
            "references",
            array(read_session_context_reference_schema()).optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`read_session_context_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadSessionContextOutput {
    /// How the retrieval ended.
    pub status: ReadSessionContextStatus,
    /// The session read.
    pub session_id: String,
    /// The session title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The session directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    /// A managed local file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The strategy used.
    pub strategy: ReadSessionContextStrategy,
    /// The query.
    pub query: String,
    /// Where the content came from.
    pub source: ReadSessionContextSource,
    /// The content.
    pub content: String,
    /// How many messages the session has.
    pub message_count: i64,
    /// How many were selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_message_count: Option<i64>,
    /// Whether the content was cut.
    pub truncated: bool,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The next topic archive page offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<i64>,
    /// The referenced messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub references: Option<Vec<ReadSessionContextReference>>,
}

/// `ReadSessionContextOutputJsonSchema`.
pub fn read_session_context_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&read_session_context_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_read_session_context_input`).
        assert_eq!(
            serde_json::to_string(&read_session_context_input_json_schema())
                .expect("schema encodes"),
            r##"{"type":"object","properties":{"sessionId":{"type":"string","pattern":"^(?:current|sess_[A-Za-z0-9._-]+)$","default":"current","description":"For topic strategy omit this field to use the current task. Other strategies require an explicit sess_* target."},"query":{"type":"string","minLength":1,"maxLength":4000,"description":"Focused natural-language description of the context needed from the target session."},"strategy":{"type":"string","enum":["relevant","handoff","topic"],"default":"relevant","description":"Use relevant for focused session retrieval, handoff for a continuation summary, or topic for original archived discussion in the current session."},"cursor":{"type":"integer","minimum":0,"description":"Topic archive page offset returned by the previous call."},"attachment":{"type":"object","properties":{"inputId":{"type":"string","minLength":1,"maxLength":256,"description":"Snapshot inputId from the topic history file; selects only an admitted input in this task."},"messageId":{"type":"string","minLength":1,"maxLength":256},"index":{"type":"integer","minimum":0}},"required":["messageId"],"additionalProperties":false,"description":"With topic strategy, download an archived message attachment to a managed local file. Index selects a resource in rich text, starting at zero."},"maxTokens":{"type":"integer","exclusiveMinimum":0,"maximum":12000,"description":"Approximate maximum tokens to return to the model."}},"required":["query"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    #[test]
    fn non_topic_strategies_need_a_session_and_defaults_apply() {
        let schema = read_session_context_input_schema();
        let error = zc_schema::zod3::parse(&schema, &json!({"query": "q"}))
            .expect_err("current needs topic");
        assert_eq!(
            error.issues[0].message,
            "Non-topic strategies require an explicit session id"
        );
        assert_eq!(
            zc_schema::zod3::parse(&schema, &json!({"query": "q", "strategy": "topic"}))
                .expect("topic parses"),
            json!({"sessionId": "current", "query": "q", "strategy": "topic"})
        );
    }
}
