//! Port of `apps/zcode-cli/packages/contracts/src/tools/off-peak.ts`: the off-peak tools,
//! session-level idle-time task creation.
//!
//! Idle-time tasks and cron automations are sibling entities: their schemas are independent
//! mirrors and must never reuse each other. The workspace and the credentials are not model
//! inputs; permissionMode, model and thoughtLevel default on the host side (yolo / the last of
//! allowed_models / the highest reasoning level), and the model overrides them only when the
//! user explicitly asks.
//!
//! This file is flagged as a Z.ai account feature (off-peak): it has no behaviour beyond its
//! schemas and types, which the tool list and the wire still need (PORTING.md section 7). The
//! `*JsonSchema` constants are functions.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, enum_, number, object, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

fn non_empty_string() -> Schema {
    string().trim().min(1)
}

/// The input of OffPeakCreate.
pub fn off_peak_create_input_schema() -> Schema {
    object([
        (
            "title",
            non_empty_string().describe(
                "Concise idle-time task title describing the deferred work, for example '重构 utils 目录' or 'Fix flaky auth tests'. Keep it short and do not include file paths.",
            ),
        ),
        (
            "prompt",
            non_empty_string().describe(
                "Instructions for the deferred run, which later continues THIS conversation unattended with the full history available, so it may refer to context already established here. State the expected deliverable explicitly (nobody will answer questions during the run); never ask the run to create, schedule, or configure another idle-time task or automation.",
            ),
        ),
        (
            "permissionMode",
            enum_(&["build", "edit", "plan", "yolo", "guarded"]).optional().describe(
                "Unattended run permission mode. Omit for the default full-automatic mode (yolo). Set only when the user explicitly asks for confirmation-gated execution: 'build' pauses for approval before changes, 'edit' auto-applies edits, 'plan' is read-only planning, 'guarded' runs like yolo but pauses once for explicitly recognized dangerous shell commands (rm -rf, git reset --hard, force push, rsync --delete, etc.).",
            ),
        ),
        (
            "model",
            non_empty_string().optional().describe(
                "Idle-plan model id. Must be one of the idle-time allowed models; omit to use the default (the newest allowed model). Set only when the user names a specific model.",
            ),
        ),
        (
            "thoughtLevel",
            non_empty_string().optional().describe(
                "Reasoning effort level for the chosen model. Omit to use the default (the highest level). Set only when the user explicitly asks for a lower reasoning effort.",
            ),
        ),
    ])
    .strict()
}

/// `"build" | "edit" | "plan" | "yolo" | "guarded"`: the unattended run's permission mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffPeakPermissionMode {
    /// `"build"`
    #[serde(rename = "build")]
    Build,
    /// `"edit"`
    #[serde(rename = "edit")]
    Edit,
    /// `"plan"`
    #[serde(rename = "plan")]
    Plan,
    /// `"yolo"`
    #[serde(rename = "yolo")]
    Yolo,
    /// `"guarded"`
    #[serde(rename = "guarded")]
    Guarded,
}

/// The type inferred from [`off_peak_create_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OffPeakCreateInput {
    pub title: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<OffPeakPermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_level: Option<String>,
}

/// `OffPeakCreateInputJsonSchema`.
pub fn off_peak_create_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&off_peak_create_input_schema())
}

/// The client-side execution state (the same values as shared's `ZCodeOffPeakTaskStatus`;
/// shared is not imported across the zod v3/v4 boundary).
pub fn off_peak_task_status_schema() -> Schema {
    enum_(&[
        "queued",
        "paused",
        "running",
        "completed",
        "failed",
        "cancelled",
    ])
}

/// The type inferred from [`off_peak_task_status_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffPeakTaskStatus {
    /// `"queued"`
    #[serde(rename = "queued")]
    Queued,
    /// `"paused"`
    #[serde(rename = "paused")]
    Paused,
    /// `"running"`
    #[serde(rename = "running")]
    Running,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
}

/// The minimal task snapshot of the end-of-turn card and OffPeakList: serverTicketId and
/// providerName are not exposed.
pub fn off_peak_task_summary_schema() -> Schema {
    object([
        ("offPeakTaskId", non_empty_string()),
        ("title", string()),
        ("status", off_peak_task_status_schema()),
        ("queuePosition", number().int().positive().optional()),
        ("sessionId", non_empty_string().optional()),
        ("createdAt", number().int().nonnegative()),
    ])
    .strict()
}

/// The type inferred from [`off_peak_task_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OffPeakTaskSummary {
    pub off_peak_task_id: String,
    pub title: String,
    pub status: OffPeakTaskStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_position: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub created_at: i64,
}

/// The output of OffPeakCreate.
pub fn off_peak_create_output_schema() -> Schema {
    object([
        ("task", off_peak_task_summary_schema()),
        ("message", non_empty_string()),
    ])
    .strict()
}

/// The type inferred from [`off_peak_create_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OffPeakCreateOutput {
    pub task: OffPeakTaskSummary,
    pub message: String,
}

/// `OffPeakCreateOutputJsonSchema`.
pub fn off_peak_create_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&off_peak_create_output_schema())
}

/// The input of OffPeakList (no fields).
pub fn off_peak_list_input_schema() -> Schema {
    object(Vec::<(&str, Schema)>::new()).strict()
}

/// The type inferred from [`off_peak_list_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OffPeakListInput {}

/// `OffPeakListInputJsonSchema`.
pub fn off_peak_list_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&off_peak_list_input_schema())
}

/// The output of OffPeakList.
pub fn off_peak_list_output_schema() -> Schema {
    object([("tasks", array(off_peak_task_summary_schema()))]).strict()
}

/// The type inferred from [`off_peak_list_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OffPeakListOutput {
    pub tasks: Vec<OffPeakTaskSummary>,
}

/// `OffPeakListOutputJsonSchema`.
pub fn off_peak_list_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&off_peak_list_output_schema())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn text(schema: JsonSchema) -> String {
        serde_json::to_string(&Value::Object(schema)).expect("serializes")
    }

    /// The golden texts of `tool_off_peak_create_input` / `tool_off_peak_list_input` in
    /// crates/zc-schema/tests/zod_golden.rs and the outputs printed by
    /// `./x js lanes/f05/obs-tools.mjs lines` (off-peak:*).
    #[test]
    fn the_json_schemas_are_the_ones_the_original_emits() {
        assert_eq!(
            text(off_peak_create_input_json_schema()),
            r##"{"type":"object","properties":{"title":{"type":"string","minLength":1,"description":"Concise idle-time task title describing the deferred work, for example '重构 utils 目录' or 'Fix flaky auth tests'. Keep it short and do not include file paths."},"prompt":{"type":"string","minLength":1,"description":"Instructions for the deferred run, which later continues THIS conversation unattended with the full history available, so it may refer to context already established here. State the expected deliverable explicitly (nobody will answer questions during the run); never ask the run to create, schedule, or configure another idle-time task or automation."},"permissionMode":{"type":"string","enum":["build","edit","plan","yolo","guarded"],"description":"Unattended run permission mode. Omit for the default full-automatic mode (yolo). Set only when the user explicitly asks for confirmation-gated execution: 'build' pauses for approval before changes, 'edit' auto-applies edits, 'plan' is read-only planning, 'guarded' runs like yolo but pauses once for explicitly recognized dangerous shell commands (rm -rf, git reset --hard, force push, rsync --delete, etc.)."},"model":{"type":"string","minLength":1,"description":"Idle-plan model id. Must be one of the idle-time allowed models; omit to use the default (the newest allowed model). Set only when the user names a specific model."},"thoughtLevel":{"type":"string","minLength":1,"description":"Reasoning effort level for the chosen model. Omit to use the default (the highest level). Set only when the user explicitly asks for a lower reasoning effort."}},"required":["title","prompt"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
        assert_eq!(
            text(off_peak_list_input_json_schema()),
            r##"{"type":"object","properties":{},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
        let task = r##"{"type":"object","properties":{"offPeakTaskId":{"type":"string","minLength":1},"title":{"type":"string"},"status":{"type":"string","enum":["queued","paused","running","completed","failed","cancelled"]},"queuePosition":{"type":"integer","exclusiveMinimum":0},"sessionId":{"type":"string","minLength":1},"createdAt":{"type":"integer","minimum":0}},"required":["offPeakTaskId","title","status","createdAt"],"additionalProperties":false}"##;
        assert_eq!(
            text(off_peak_create_output_json_schema()),
            format!(
                r##"{{"type":"object","properties":{{"task":{task},"message":{{"type":"string","minLength":1}}}},"required":["task","message"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}}"##
            )
        );
        assert_eq!(
            text(off_peak_list_output_json_schema()),
            format!(
                r##"{{"type":"object","properties":{{"tasks":{{"type":"array","items":{task}}}}},"required":["tasks"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}}"##
            )
        );
    }
}
