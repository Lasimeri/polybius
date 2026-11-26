//! Port of `apps/zcode-cli/packages/contracts/src/tools/escalate.ts`: an actor escalates a
//! blocking question to the main agent.
//!
//! It is injected into actor sessions exactly like `submit_result` (registered when the port is
//! present, added back by core even under `tools: "none"`), but the two settle different things:
//! submit settles **the result of this ask**, escalate settles **one question and answer**.
//!
//! The output is deliberately "a flat object with a discriminator" rather than a union: both
//! branches are ordinary tool results (not errors), the model only reads one text, and the
//! discriminator `status` only serves logs and result projection.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; the enums are Rust
//! enums.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, enum_, object, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const ESCALATE_TOOL_NAME: &str = "escalate";

/// The input of escalate.
pub fn escalate_input_schema() -> Schema {
    object([
        (
            "question",
            string().min(1).describe(
                "The single focused question that unblocks you. One question per call, answerable in a sentence.",
            ),
        ),
        (
            "context",
            string().optional().describe(
                "What you already tried and where exactly you are stuck \u{2014} the evidence the answerer needs.",
            ),
        ),
    ])
    .strict()
}

/// The type inferred from [`escalate_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EscalateInput {
    /// The question.
    pub question: String,
    /// What was tried and where it is stuck.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

/// `EscalateInputJsonSchema`.
pub fn escalate_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&escalate_input_schema())
}

/// The outcome of an escalation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EscalateStatus {
    /// `"answered"`
    #[serde(rename = "answered")]
    Answered,
    /// `"refused"`
    #[serde(rename = "refused")]
    Refused,
}

/// Why an escalation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EscalateRefusalReason {
    /// `"budget_exhausted"`
    #[serde(rename = "budget_exhausted")]
    BudgetExhausted,
    /// `"no_active_ask"`
    #[serde(rename = "no_active_ask")]
    NoActiveAsk,
}

/// The outcome of one escalation.
///
/// - `answered`: `message` is the main agent's answer verbatim, `qid` the globally unique id of
///   this question and answer.
/// - `refused`: `message` states the situation and the next step (budget used up / no ask in
///   flight), `reason` is the discriminating key. **This is not an error**: rendering "budget
///   used up" as an error tool_result makes the model treat it as a retryable fault and hit the
///   same wall again and again, the very behaviour this feature removes.
pub fn escalate_output_schema() -> Schema {
    object([
        ("status", enum_(&["answered", "refused"])),
        ("message", string()),
        // Only present for `answered`.
        ("qid", string().optional()),
        // Only present for `refused`.
        (
            "reason",
            enum_(&["budget_exhausted", "no_active_ask"]).optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`escalate_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EscalateOutput {
    /// The outcome.
    pub status: EscalateStatus,
    /// The answer or the refusal text.
    pub message: String,
    /// Only present for `answered`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qid: Option<String>,
    /// Only present for `refused`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<EscalateRefusalReason>,
}

/// `EscalateOutputJsonSchema`.
pub fn escalate_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&escalate_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_escalate_input`).
        let expected = r##"{"type":"object","properties":{"question":{"type":"string","minLength":1,"description":"The single focused question that unblocks you. One question per call, answerable in a sentence."},"context":{"type":"string","description":"What you already tried and where exactly you are stuck @EM@ the evidence the answerer needs."}},"required":["question"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##;
        assert_eq!(
            serde_json::to_string(&escalate_input_json_schema()).expect("schema encodes"),
            expected.replace("@EM@", "\u{2014}")
        );
    }
}
