//! Port of `apps/zcode-cli/packages/contracts/src/tools/respond-to-coordinator.ts`: the tool a
//! delegated agent uses to answer its coordinator.
//!
//! Differences from the TypeScript: the JSON Schema constant is a function; the `status` enum is
//! a Rust enum.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, enum_, object, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const RESPOND_TO_COORDINATOR_TOOL_NAME: &str = "RespondToCoordinator";

/// The largest response, in characters.
pub const RESPOND_TO_COORDINATOR_MAX_CONTENT_CHARS: usize = 20_000;

/// The input of RespondToCoordinator.
pub fn respond_to_coordinator_input_schema() -> Schema {
    object([
        (
            "summary",
            string()
                .min(1)
                .max(200)
                .describe("Short summary of the response."),
        ),
        (
            "message",
            string()
                .min(1)
                .max(RESPOND_TO_COORDINATOR_MAX_CONTENT_CHARS)
                .describe("Response or progress update for the coordinator."),
        ),
    ])
    .strict()
}

/// The type inferred from [`respond_to_coordinator_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RespondToCoordinatorInput {
    /// Short summary of the response.
    pub summary: String,
    /// Response or progress update for the coordinator.
    pub message: String,
}

/// `RespondToCoordinatorInputJsonSchema`.
pub fn respond_to_coordinator_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&respond_to_coordinator_input_schema())
}

/// Whether a delivery succeeded (`"success" | "failed"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RespondToCoordinatorStatus {
    /// `"success"`
    #[serde(rename = "success")]
    Success,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
}

/// The output of RespondToCoordinator.
pub fn respond_to_coordinator_output_schema() -> Schema {
    object([
        ("status", enum_(&["success", "failed"])),
        ("responseId", string()),
        ("message", string()),
        ("error", string().optional()),
    ])
    .strict()
}

/// The type inferred from [`respond_to_coordinator_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RespondToCoordinatorOutput {
    /// Whether the response was delivered.
    pub status: RespondToCoordinatorStatus,
    /// The id of the response.
    pub response_id: String,
    /// What happened.
    pub message: String,
    /// Why the delivery failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_respond_to_coordinator_input`).
        assert_eq!(
            serde_json::to_string(&respond_to_coordinator_input_json_schema())
                .expect("schema encodes"),
            r##"{"type":"object","properties":{"summary":{"type":"string","minLength":1,"maxLength":200,"description":"Short summary of the response."},"message":{"type":"string","minLength":1,"maxLength":20000,"description":"Response or progress update for the coordinator."}},"required":["summary","message"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
