//! Port of `packages/shared/src/zcode-protocol-v4/workflow-run-settings-command.ts`:
//! `amendWorkflowRunSettings`, changing the two settings of a run from the GUI.
//!
//! Split out of command.ts (the max-lines gate): the payload, the accepted result and the
//! rejection vocabulary belong to one command; the bootstrap mints the fault code and the UI
//! looks up the text, and both sides share this one vocabulary so they cannot drift.

use serde::{Deserialize, Serialize};
use zc_json::Maybe;
use zc_schema::{Schema, enum_, literal, number, object, string};

use super::workflow_runs::WORKFLOW_RUNS_LIMITS;
use crate::zcode_task_types_core::literal_tag;

/// The command payload. Both settings keep the tool's tri-state rule: omitted = keep, `null` =
/// back to the default (the session model / the default concurrency), a value = set. The GUI
/// sends only the settings the user changed. Deliberately without baseRevision: the same kind
/// as cancelBackgroundWork / resumeWorkflowRun (the workflowRuns surface is revision-free).
pub fn amend_workflow_run_settings_payload_schema() -> Schema {
    object([
        ("workId", string()),
        (
            "subagentModel",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_subagent_model_length)
                .nullable()
                .optional(),
        ),
        (
            "maxConcurrency",
            number().int().min(1).nullable().optional(),
        ),
    ])
}

/// The type inferred from [`amend_workflow_run_settings_payload_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AmendWorkflowRunSettingsPayload {
    /// The same as runId, the identity equation of cancel and resume.
    pub work_id: String,
    /// The canonical string `providerId/modelId[$level]`; `null` = the subagents go back to
    /// the session model.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub subagent_model: Maybe<String>,
    /// The bound of concurrently running subagents; `null` = lift this run's own bound (back
    /// to the default concurrency). There is no upper bound: above the default is fine.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub max_concurrency: Maybe<u64>,
}

/// The result of the accepted ACK. `runId` / `toolCallId` name the **new** run (toolCallId =
/// `settings-<uuid>`, joining the run card of the settings turn with the detail page);
/// `supersededRunId` is only present when the old run was still in flight and this adjustment
/// stopped it.
pub fn amend_workflow_run_settings_result_schema() -> Schema {
    object([
        ("type", literal("amendWorkflowRunSettings")),
        ("runId", string().min(1)),
        ("toolCallId", string().min(1)),
        ("supersededRunId", string().min(1).optional()),
    ])
}

literal_tag!(
    /// `type: "amendWorkflowRunSettings"`.
    AmendWorkflowRunSettingsResultType => "amendWorkflowRunSettings"
);

/// The type inferred from [`amend_workflow_run_settings_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AmendWorkflowRunSettingsResult {
    /// `"amendWorkflowRunSettings"`.
    #[serde(rename = "type")]
    pub type_: AmendWorkflowRunSettingsResultType,
    /// The new run.
    pub run_id: String,
    /// The tool call of the new run.
    pub tool_call_id: String,
    /// The run this adjustment stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_run_id: Option<String>,
}

/// The rejection vocabulary. Every rejection happens before anything is stopped or created:
/// not_found / not_configurable / unchanged / script_missing / model_unavailable /
/// compile_failed are the command's own checks, missing_boundaries is the port's precheck,
/// start_failed is an absent or throwing port.
pub fn workflow_run_settings_rejection_reason_schema() -> Schema {
    enum_(WorkflowRunSettingsRejectionReason::VALUES)
}

crate::wire_string_enum! {
    /// The type inferred from [`workflow_run_settings_rejection_reason_schema`].
    pub enum WorkflowRunSettingsRejectionReason {
        /// `"not_found"`
        NotFound = "not_found",
        /// `"not_configurable"`
        NotConfigurable = "not_configurable",
        /// `"unchanged"`
        Unchanged = "unchanged",
        /// `"script_missing"`
        ScriptMissing = "script_missing",
        /// `"model_unavailable"`
        ModelUnavailable = "model_unavailable",
        /// `"compile_failed"`
        CompileFailed = "compile_failed",
        /// `"missing_boundaries"`
        MissingBoundaries = "missing_boundaries",
        /// `"start_failed"`
        StartFailed = "start_failed",
    }
}

/// The full fault code is the prefix plus the reason; the same family as
/// workflowRunResumeRejected.
pub const WORKFLOW_RUN_SETTINGS_REJECTED_FAULT_PREFIX: &str =
    "fault.command.workflowRunSettingsRejected.";

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn payload_keeps_the_tri_state() {
        let cases = [
            json!({"workId": "r"}),
            json!({"workId": "r", "subagentModel": null, "maxConcurrency": null}),
            json!({"workId": "r", "subagentModel": "p/m", "maxConcurrency": 9}),
        ];
        for value in cases {
            let parsed = amend_workflow_run_settings_payload_schema()
                .parse(&value)
                .expect("valid");
            let typed: AmendWorkflowRunSettingsPayload =
                zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
            assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        }
        assert!(
            !amend_workflow_run_settings_payload_schema()
                .safe_parse(&json!({"workId": "r", "maxConcurrency": 0}))
                .success
        );
        let result = json!({"type": "amendWorkflowRunSettings", "runId": "n",
            "toolCallId": "settings-1"});
        let typed: AmendWorkflowRunSettingsResult = zc_schema::typed::from_value(
            amend_workflow_run_settings_result_schema()
                .parse(&result)
                .expect("valid"),
        )
        .expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), result);
        assert_eq!(WorkflowRunSettingsRejectionReason::VALUES.len(), 8);
    }
}
