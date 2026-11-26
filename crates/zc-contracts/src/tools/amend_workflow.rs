//! Port of `apps/zcode-cli/packages/contracts/src/tools/amend-workflow.ts`: the AmendWorkflow
//! tool, which revises a run (stops it if it is still going, imports its finished work, starts
//! the revision).
//!
//! Why it is a tool apart from CreateWorkflow: a revision is **another action and another card**;
//! the model is not starting something but changing what the user is looking at, and the
//! predecessor may still run. Both share one output shape, so the executor's background tracking,
//! the `backgrounded` contract and the display payload exist once.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; the three-state
//! fields (`x?: T | null`) are `zc_json::Maybe<T>`; `.nonempty()` arrays are plain `Vec`s whose
//! emptiness the schema refuses.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, string};

use super::contract::True;
use super::json_schema::to_tool_json_schema;
use super::list_workflow_runs::{
    WORKFLOW_RUN_LIFECYCLE_STATUSES, WORKFLOW_RUN_STOP_REASONS, WorkflowRunLifecycleStatus,
    WorkflowRunStopReason,
};
use super::workflow_settings::{
    WorkflowAdjustableSettings, WorkflowModelBindings, workflow_adjustable_settings_schema,
    workflow_model_bindings_schema,
};
use crate::model::index::JsonSchema;

/// The tool name.
pub const AMEND_WORKFLOW_TOOL_NAME: &str = "AmendWorkflow";

/// The violation text of "give at most one revised script". The same place and tone as
/// `CREATE_WORKFLOW_SOURCE_ERROR`; unlike it, giving neither is **legal** here: it means "keep the
/// predecessor's script".
pub const AMEND_WORKFLOW_SOURCE_ERROR: &str = "Provide at most one revised script: `path` for the script file you edited (the usual form), or `script` for the whole revised script inline. Passing both is ambiguous; omit both to keep the predecessor's script unchanged.";

/// The model-facing input. Only `run_id` is required, every other field keeps one rule:
/// **omitted means the predecessor's**. `predecessor` is not here: it is the fact resolveInput
/// fills in (below), and the model's JSON schema does not list it.
fn amend_workflow_model_input_shape() -> Vec<(&'static str, Schema)> {
    vec![
        (
            "run_id",
            string().min(1).describe(
                "ID of the run to amend (from a result, a notification, GetWorkflowRun or ListWorkflowRuns).",
            ),
        ),
        // Omitting both `script` and `path` keeps the predecessor's archived script: a revision
        // that only changes settings need not copy a script of thousands of tokens again. The
        // same lifecycle as the two settings: `resolveInput` reads the predecessor's script into
        // the input and stamps `predecessor.script_inherited`, after which hooks, the
        // confirmation window and the handler all face one script. The runtime schema must
        // still accept absence: after a hook rewrite the call runner validates the model's
        // original shape again.
        (
            "script",
            string().min(1).optional().describe(
                "The whole revised script, inline. This OR `path`, never both; omit both to keep the predecessor's script.",
            ),
        ),
        // The usual source of a revision: the predecessor's script file changed in place by a
        // line, and the same path handed back. Inline is still accepted, but it streams the whole
        // script again, the very cost this path saves.
        (
            "path",
            string().min(1).optional().describe(
                "The revised script's file, usually the predecessor's own script file edited in place. This OR `script`, never both.",
            ),
        ),
        (
            "name",
            string()
                .min(1)
                .optional()
                .describe("Display label for the new run; defaults to the predecessor's."),
        ),
        // Three states (docs/dynamic-workflow/concurrency.md, "Two bounds on a run"): omitted
        // keeps the predecessor's bound, `null` lifts it (back to the default concurrency), a
        // number sets it (rounded down to at least 1, no upper limit). The three states only
        // live until `resolveInput`, which normalizes them to a number or absence, so the
        // confirmation window and the handler read the value that takes effect. The runtime
        // schema keeps `nullable` because the call runner validates the model's original shape
        // again after a hook rewrite.
        (
            "max_concurrency",
            number().int().positive().nullable().optional().describe(
                "Omit to keep the predecessor's limit, null to return to the default, a number to set one above or below it (only when the user asks).",
            ),
        ),
        // Three states, word for word the rule of `max_concurrency`: omitted keeps the
        // predecessor's choice (`resolveInput` fills it in from the predecessor's snapshot and
        // **resolves it again**, so a model that was deleted fails now rather than at the
        // subagent's first word), `null` clears it (back to the session model), a string sets
        // it. The three states only live until `resolveInput`, which normalizes them to one
        // canonical string or absence.
        (
            "subagent_model",
            string().trim().min(1).nullable().optional().describe(
                "Omit to keep the predecessor's choice, null for the session model, a model id to set one (only when the user asks, never a model under another provider the user did not name \u{2014} ask them first if one would help).",
            ),
        ),
    ]
}

/// The predecessor facts resolveInput fills in (step 2).
///
/// The permission decision (runs of this session need no confirmation) and the confirmation
/// window ("still running, will be stopped") both read it, both before the handler and both
/// synchronously, so resolveInput (asynchronous, the only port read of the whole flow) computes
/// it into the input. Normalization **always overwrites** it: a model forging it has no effect
/// (the same precedent as saved.path).
pub fn amend_workflow_predecessor_schema() -> Schema {
    object([
        ("name", string().min(1).optional()),
        ("status", enum_(&WORKFLOW_RUN_LIFECYCLE_STATUSES)),
        ("stop_reason", enum_(&WORKFLOW_RUN_STOP_REASONS).optional()),
        ("owned_by_this_session", boolean()),
        // Neither `script` nor `path` was given this time, and the input's `script` was read by
        // resolveInput from the predecessor's archive. Its only value is "present means true":
        // the confirmation window says "script unchanged" in the lineage row, the handler
        // switches to the "kept" text and first diagnostic sentence. Overwritten with the whole
        // block, a forgery has no effect.
        ("script_inherited", literal(true).optional()),
        // The providers this revision lets subagents use that neither the predecessor nor the
        // session used (deduplicated, alphabetical), present only when there are new ones.
        // resolveInput computes it from the session model, the models on the predecessor's
        // `run-launched` and this call's normalized models, overwritten with the whole block:
        // the model can neither forge nor erase it. Present means leaving the no-confirmation
        // rule of this session's runs (`is_amend_workflow_owned_predecessor`): a fully qualified
        // model name only proves an explicit spelling, not that the user named it.
        (
            "introduces_providers",
            array(string().min(1)).min(1).optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`amend_workflow_predecessor_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmendWorkflowPredecessor {
    /// The predecessor's label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its lifecycle status.
    pub status: WorkflowRunLifecycleStatus,
    /// Why it stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// It belongs to this session.
    pub owned_by_this_session: bool,
    /// The script was inherited from the predecessor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_inherited: Option<True>,
    /// New providers this revision introduces (non-empty when present).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub introduces_providers: Option<Vec<String>>,
}

/// "This predecessor belongs to this session and was not stopped by the user": the owner rule
/// that needs no confirmation (docs/dynamic-workflow/launch.md, "Amending this session's
/// runs").
///
/// It lives in the contract rather than the permission service because it now has **two**
/// readers that must agree to the letter: the permission service lets it through in the
/// always-ask branch, and when an in-place concurrency change meets `not_live` the handler
/// decides with it whether the revision it falls back to would have opened the window ("When
/// the port says `not_live`"). Two copies would one day let a call that approved nothing quietly
/// start a new run.
///
/// It takes `unknown`: the permission service has the unparsed tool input, the handler the
/// parsed fact block.
pub fn is_amend_workflow_owned_predecessor(predecessor: Option<&Value>) -> bool {
    let Some(facts) = predecessor.and_then(Value::as_object) else {
        return false;
    };
    // A revision that introduces new providers is outside the no-confirmation rule: the key
    // present means ask as usual (docs/dynamic-workflow/launch.md, "Amending this session's
    // runs"). Bugfix: ownership alone used to be checked, so the main agent could move the
    // subagents onto another bill without the user by writing a fully qualified model name of
    // another provider.
    facts.get("owned_by_this_session") == Some(&Value::Bool(true))
        && facts.get("stop_reason").and_then(Value::as_str) != Some("user")
        && !facts.contains_key("introduces_providers")
}

/// The runtime input: the model-facing keys plus the filled-in `predecessor` and
/// `script_line_offset`. `.strict()`: an old spelling such as `resume_from` is a visible error
/// here too.
pub fn amend_workflow_input_schema() -> Schema {
    let mut shape = amend_workflow_model_input_shape();
    shape.push((
        "predecessor",
        amend_workflow_predecessor_schema().optional(),
    ));
    // The body line to file line offset, non-zero only when the `path` file carries a
    // `/* zcode-workflow` block. The same stance as `predecessor`: a resolved result, not a
    // parameter to fill; the model's JSON schema does not list it.
    shape.push((
        "script_line_offset",
        number().int().nonnegative().optional(),
    ));
    // The two settings the confirmation window can adjust, the same block and fill-in rule as
    // CreateWorkflow (workflow-settings.ts).
    shape.push((
        "adjustable_settings",
        workflow_adjustable_settings_schema().optional(),
    ));
    // The bindings the models the new script names resolve to, the same block as CreateWorkflow
    // (a namesake keeps the predecessor's binding, see launch.md).
    shape.push((
        "model_bindings",
        workflow_model_bindings_schema().optional(),
    ));
    object(shape).strict()
}

/// The type inferred from [`amend_workflow_input_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AmendWorkflowInput {
    /// The run to amend.
    pub run_id: String,
    /// The revised script, inline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// The revised script's file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The new run's label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The concurrency bound (absent: keep, `null`: default, number: set).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub max_concurrency: Maybe<i64>,
    /// The subagent model (absent: keep, `null`: session model, string: set).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub subagent_model: Maybe<String>,
    /// The filled-in predecessor facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor: Option<AmendWorkflowPredecessor>,
    /// The body line to file line offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_line_offset: Option<i64>,
    /// The adjustable settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjustable_settings: Option<WorkflowAdjustableSettings>,
    /// The model bindings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_bindings: Option<WorkflowModelBindings>,
}

/// The JSON schema given to the model: without `predecessor`, `script_line_offset`,
/// `adjustable_settings` and `model_bindings`.
pub fn amend_workflow_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&object(amend_workflow_model_input_shape()).strict())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_amend_workflow_input`).
        let expected = r##"{"type":"object","properties":{"run_id":{"type":"string","minLength":1,"description":"ID of the run to amend (from a result, a notification, GetWorkflowRun or ListWorkflowRuns)."},"script":{"type":"string","minLength":1,"description":"The whole revised script, inline. This OR `path`, never both; omit both to keep the predecessor's script."},"path":{"type":"string","minLength":1,"description":"The revised script's file, usually the predecessor's own script file edited in place. This OR `script`, never both."},"name":{"type":"string","minLength":1,"description":"Display label for the new run; defaults to the predecessor's."},"max_concurrency":{"description":"Omit to keep the predecessor's limit, null to return to the default, a number to set one above or below it (only when the user asks).","oneOf":[{"type":"integer","exclusiveMinimum":0},{"type":"null"}]},"subagent_model":{"description":"Omit to keep the predecessor's choice, null for the session model, a model id to set one (only when the user asks, never a model under another provider the user did not name @EM@ ask them first if one would help).","oneOf":[{"type":"string","minLength":1},{"type":"null"}]}},"required":["run_id"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##;
        assert_eq!(
            serde_json::to_string(&amend_workflow_input_json_schema()).expect("schema encodes"),
            expected.replace("@EM@", "\u{2014}")
        );
    }

    #[test]
    fn owned_predecessors_need_ownership_no_user_stop_and_no_new_provider() {
        let cases = [
            (json!({"owned_by_this_session": true}), true),
            (
                json!({"owned_by_this_session": true, "stop_reason": "user"}),
                false,
            ),
            (
                json!({"owned_by_this_session": true, "introduces_providers": ["x"]}),
                false,
            ),
            (json!({"owned_by_this_session": "true"}), false),
            (json!(null), false),
        ];
        for (facts, expected) in cases {
            assert_eq!(
                is_amend_workflow_owned_predecessor(Some(&facts)),
                expected,
                "{facts}"
            );
        }
    }
}
