//! Port of `apps/zcode-cli/packages/contracts/src/tools/send-message.ts`: the SendMessage tool,
//! which sends a message to a local agent.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; the enums are Rust
//! enums.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, enum_, object, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const SEND_MESSAGE_TOOL_NAME: &str = "SendMessage";

/// The largest message, in characters.
pub const SEND_MESSAGE_MAX_CONTENT_CHARS: usize = 20_000;

/// The input of SendMessage.
pub fn send_message_input_schema() -> Schema {
    object([
        (
            "to",
            string()
                .min(1)
                .max(200)
                .describe("Recipient: local agent ID returned by Agent (format agent_<uuid>)."),
        ),
        (
            "summary",
            string()
                .min(1)
                .max(200)
                .describe("A 5-10 word summary shown as a preview in the UI."),
        ),
        (
            "message",
            string()
                .min(1)
                .max(SEND_MESSAGE_MAX_CONTENT_CHARS)
                .describe("Plain text message content"),
        ),
    ])
    .strict()
}

/// The type inferred from [`send_message_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendMessageInput {
    /// The recipient agent.
    pub to: String,
    /// The preview summary.
    pub summary: String,
    /// The message.
    pub message: String,
}

/// `SendMessageInputJsonSchema`.
pub fn send_message_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&send_message_input_schema())
}

/// Whether the message was delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SendMessageStatus {
    /// `"success"`
    #[serde(rename = "success")]
    Success,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
}

/// How the message reached the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SendMessageDelivery {
    /// `"queued"`
    #[serde(rename = "queued")]
    Queued,
    /// `"steered"`
    #[serde(rename = "steered")]
    Steered,
    /// `"resumed_background"`
    #[serde(rename = "resumed_background")]
    ResumedBackground,
}

/// The output of SendMessage.
pub fn send_message_output_schema() -> Schema {
    object([
        ("status", enum_(&["success", "failed"])),
        ("messageId", string()),
        ("agentId", string().optional()),
        (
            "delivery",
            enum_(&["queued", "steered", "resumed_background"]).optional(),
        ),
        ("error", string().optional()),
        ("message", string().optional()),
        ("outputFile", string().optional()),
        ("taskId", string().optional()),
    ])
    .strict()
}

/// The type inferred from [`send_message_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageOutput {
    /// Whether the message was delivered.
    pub status: SendMessageStatus,
    /// The id of the message.
    pub message_id: String,
    /// The recipient agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// How the message reached the agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<SendMessageDelivery>,
    /// Why the delivery failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// A note for the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The output file of a resumed agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_file: Option<String>,
    /// The background task of a resumed agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

/// `SendMessageOutputJsonSchema`.
pub fn send_message_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&send_message_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_send_message_input`).
        assert_eq!(
            serde_json::to_string(&send_message_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"to":{"type":"string","minLength":1,"maxLength":200,"description":"Recipient: local agent ID returned by Agent (format agent_<uuid>)."},"summary":{"type":"string","minLength":1,"maxLength":200,"description":"A 5-10 word summary shown as a preview in the UI."},"message":{"type":"string","minLength":1,"maxLength":20000,"description":"Plain text message content"}},"required":["to","summary","message"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
