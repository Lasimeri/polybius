//! Port of `apps/zcode-cli/packages/contracts/src/tools/plan-mode.ts`: the plan mode tools (the
//! plan approval flow).
//!
//! Differences from the TypeScript:
//! - The JSON Schema constants are functions; the modes are `CollaborationMode`
//!   (`Exclude<CollaborationMode, "plan">` is the same enum, the schema refuses `plan`).
//! - `SessionModePort` is a blocking `Send + Sync` trait returning `Result<_, PortError>`; its
//!   optional getters `supportsPermissionFullAccess?()` / `isPlanEnabled?()` return `Option<bool>`
//!   (default `None`, not provided).
//! - `approved: true` is `tools::contract::True`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_schema::{Schema, array, boolean, enum_, literal, object, string, unknown};

use super::contract::True;
use super::json_schema::to_tool_json_schema;
use crate::interfaces::session_port::{CollaborationMode, PortError};
use crate::model::index::JsonSchema;
use crate::tracing::tracer::TraceContext;

/// The name of EnterPlanMode.
pub const ENTER_PLAN_MODE_TOOL_NAME: &str = "EnterPlanMode";
/// The name of ExitPlanMode.
pub const EXIT_PLAN_MODE_TOOL_NAME: &str = "ExitPlanMode";

/// The longest plan, in characters.
pub const PLAN_MODE_MAX_PLAN_CHARS: usize = 20_000;

const ALL_MODES: [&str; 6] = ["plan", "build", "edit", "yolo", "guarded", "auto"];
const NON_PLAN_MODES: [&str; 5] = ["build", "edit", "yolo", "guarded", "auto"];

/// The input of EnterPlanMode: no parameters.
pub fn enter_plan_mode_input_schema() -> Schema {
    object(Vec::<(&str, Schema)>::new()).strict()
}

/// The type inferred from [`enter_plan_mode_input_schema`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnterPlanModeInput {}

/// `EnterPlanModeInputJsonSchema`.
pub fn enter_plan_mode_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&enter_plan_mode_input_schema())
}

/// The output of EnterPlanMode.
pub fn enter_plan_mode_output_schema() -> Schema {
    object([
        (
            "message",
            string()
                .min(1)
                .describe("Confirmation that plan mode was entered."),
        ),
        (
            "previousMode",
            enum_(&ALL_MODES).describe("Session mode before EnterPlanMode ran."),
        ),
        (
            "mode",
            enum_(&ALL_MODES).describe("Current permission mode."),
        ),
        ("planEnabled", boolean().optional()),
        ("previousPlanEnabled", boolean().optional()),
    ])
    .strict()
}

/// The type inferred from [`enter_plan_mode_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterPlanModeOutput {
    /// The confirmation.
    pub message: String,
    /// The mode before.
    pub previous_mode: CollaborationMode,
    /// The current mode.
    pub mode: CollaborationMode,
    /// Whether plan is enabled now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    /// Whether plan was enabled before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_plan_enabled: Option<bool>,
}

/// `EnterPlanModeOutputJsonSchema`.
pub fn enter_plan_mode_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&enter_plan_mode_output_schema())
}

/// One prompt-based permission requested with a plan.
pub fn exit_plan_mode_allowed_prompt_schema() -> Schema {
    object([
        (
            "tool",
            enum_(&["Bash"]).describe("The tool this prompt applies to"),
        ),
        (
            "prompt",
            string().describe(
                "Semantic description of the action, e.g. \"run tests\", \"install dependencies\"",
            ),
        ),
    ])
    .strict()
}

/// The tool an allowed prompt applies to (only `"Bash"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExitPlanModeAllowedTool {
    /// `"Bash"`
    Bash,
}

/// The type inferred from [`exit_plan_mode_allowed_prompt_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitPlanModeAllowedPrompt {
    /// The tool.
    pub tool: ExitPlanModeAllowedTool,
    /// What the permission covers.
    pub prompt: String,
}

// The plan file must keep the raw string that was finally approved; the blank check only looks
// at the trimmed content and the plan is never rewritten in a schema transform.
fn exit_plan_mode_plan_schema() -> Schema {
    string()
        .min(1)
        .max(PLAN_MODE_MAX_PLAN_CHARS)
        .refine(
            |value| {
                value
                    .as_str()
                    .is_some_and(|text| !text.trim_matches(is_js_whitespace).is_empty())
            },
            "String must contain at least 1 character(s)",
        )
        .describe("The implementation plan to present to the user for approval.")
}

/// The input of ExitPlanMode (unknown keys pass through).
pub fn exit_plan_mode_input_schema() -> Schema {
    object([
        ("plan", exit_plan_mode_plan_schema()),
        (
            "allowedPrompts",
            array(exit_plan_mode_allowed_prompt_schema())
                .optional()
                .describe(
                    "Prompt-based permissions needed to implement the plan. These describe categories of actions rather than specific commands.",
                ),
        ),
    ])
    .catchall(unknown())
}

/// The type inferred from [`exit_plan_mode_input_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExitPlanModeInput {
    /// The plan.
    pub plan: String,
    /// The requested permissions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_prompts: Option<Vec<ExitPlanModeAllowedPrompt>>,
    /// Any other keys.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `ExitPlanModeInputJsonSchema`.
pub fn exit_plan_mode_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&exit_plan_mode_input_schema())
}

/// The output of ExitPlanMode.
pub fn exit_plan_mode_output_schema() -> Schema {
    object([
        (
            "plan",
            string()
                .nullable()
                .describe("The plan that was approved by the user."),
        ),
        (
            "approved",
            literal(true).describe("True when the user approved exiting plan mode."),
        ),
        (
            "previousMode",
            enum_(&ALL_MODES).describe("Previous permission mode."),
        ),
        ("planEnabled", boolean().optional()),
        ("previousPlanEnabled", boolean().optional()),
        (
            "mode",
            enum_(&NON_PLAN_MODES).describe("Current session mode after exiting plan mode."),
        ),
        (
            "allowedPrompts",
            array(exit_plan_mode_allowed_prompt_schema()).optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`exit_plan_mode_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExitPlanModeOutput {
    /// The approved plan.
    pub plan: Option<String>,
    /// Always `true`.
    pub approved: True,
    /// The mode before.
    pub previous_mode: CollaborationMode,
    /// Whether plan is enabled now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    /// Whether plan was enabled before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_plan_enabled: Option<bool>,
    /// The mode after (never `plan`).
    pub mode: CollaborationMode,
    /// The granted permissions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_prompts: Option<Vec<ExitPlanModeAllowedPrompt>>,
}

/// `ExitPlanModeOutputJsonSchema`.
pub fn exit_plan_mode_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&exit_plan_mode_output_schema())
}

/// The input of a mode transition.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionModeTransitionInput {
    /// The tool call that asked for it.
    pub tool_call_id: Option<String>,
    /// The trace.
    pub trace_context: Option<TraceContext>,
}

/// The outcome of entering plan mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnterPlanModeTransitionResult {
    /// The current mode.
    pub mode: CollaborationMode,
    /// The mode before.
    pub previous_mode: CollaborationMode,
    /// Whether plan is enabled now.
    pub plan_enabled: Option<bool>,
    /// Whether plan was enabled before.
    pub previous_plan_enabled: Option<bool>,
}

/// The outcome of leaving plan mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitPlanModeTransitionResult {
    /// The current mode (never `plan`).
    pub mode: CollaborationMode,
    /// The mode before.
    pub previous_mode: CollaborationMode,
    /// Whether plan is enabled now.
    pub plan_enabled: Option<bool>,
    /// Whether plan was enabled before.
    pub previous_plan_enabled: Option<bool>,
}

/// The session's mode switch.
pub trait SessionModePort: Send + Sync {
    /// Whether the session supports full access (optional; `None` when not provided).
    fn supports_permission_full_access(&self) -> Option<bool> {
        None
    }

    /// Whether plan is enabled (optional; `None` when not provided).
    fn is_plan_enabled(&self) -> Option<bool> {
        None
    }

    /// The current mode.
    fn get_mode(&self) -> CollaborationMode;

    /// The mode before plan mode (never `plan`).
    fn get_pre_plan_mode(&self) -> Option<CollaborationMode>;

    /// Enters plan mode.
    fn enter_plan_mode(
        &self,
        input: Option<&SessionModeTransitionInput>,
    ) -> Result<EnterPlanModeTransitionResult, PortError>;

    /// Leaves plan mode.
    fn exit_plan_mode(
        &self,
        input: Option<&SessionModeTransitionInput>,
    ) -> Result<ExitPlanModeTransitionResult, PortError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exit_input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_exit_plan_mode_input`).
        assert_eq!(
            serde_json::to_string(&exit_plan_mode_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"plan":{"type":"string","minLength":1,"maxLength":20000,"description":"The implementation plan to present to the user for approval."},"allowedPrompts":{"type":"array","items":{"type":"object","properties":{"tool":{"type":"string","enum":["Bash"],"description":"The tool this prompt applies to"},"prompt":{"type":"string","description":"Semantic description of the action, e.g. \"run tests\", \"install dependencies\""}},"required":["tool","prompt"],"additionalProperties":false},"description":"Prompt-based permissions needed to implement the plan. These describe categories of actions rather than specific commands."}},"required":["plan"],"additionalProperties":{},"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
        assert_eq!(
            serde_json::to_string(&enter_plan_mode_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    #[test]
    fn a_blank_plan_is_refused_without_rewriting() {
        let schema = exit_plan_mode_input_schema();
        let error =
            zc_schema::zod3::parse(&schema, &json!({"plan": "   "})).expect_err("blank plan");
        assert_eq!(
            error.issues[0].message,
            "String must contain at least 1 character(s)"
        );
        assert_eq!(
            zc_schema::zod3::parse(&schema, &json!({"plan": " p ", "x": 1})).expect("valid plan"),
            json!({"plan": " p ", "x": 1})
        );
    }
}
