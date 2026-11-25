//! Port of `packages/shared/src/zcode-protocol-v4/workflow-command-rejections.ts`: the rejection
//! vocabulary and fault prefixes of the dynamic workflow commands, split out of `command.ts`
//! (which is at its max-lines limit) and re-exported by it, so existing import paths do not
//! change.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, enum_};

/// The `startSavedWorkflow` rejection vocabulary (docs/dynamic-workflow/launch.md "On the
/// agent"): the bootstrap handler mints the fault code and the UI launcher looks up the i18n
/// text, and both sides share this enum so they cannot drift.
///
/// `invalid_name` / `not_found`: the resolve phase; `invalid_args`: argument validation;
/// `compile_failed`: `analyzeScript` diagnostics; `session_busy`: the session has an active
/// turn; `start_failed`: every other startup failure before `port.submit`.
pub fn saved_workflow_start_rejection_reason_schema() -> Schema {
    enum_(&[
        "invalid_name",
        "not_found",
        "invalid_args",
        "compile_failed",
        "session_busy",
        "start_failed",
    ])
}

/// The type inferred from [`saved_workflow_start_rejection_reason_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedWorkflowStartRejectionReason {
    /// `"invalid_name"`
    InvalidName,
    /// `"not_found"`
    NotFound,
    /// `"invalid_args"`
    InvalidArgs,
    /// `"compile_failed"`
    CompileFailed,
    /// `"session_busy"`
    SessionBusy,
    /// `"start_failed"`
    StartFailed,
}

impl SavedWorkflowStartRejectionReason {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            SavedWorkflowStartRejectionReason::InvalidName => "invalid_name",
            SavedWorkflowStartRejectionReason::NotFound => "not_found",
            SavedWorkflowStartRejectionReason::InvalidArgs => "invalid_args",
            SavedWorkflowStartRejectionReason::CompileFailed => "compile_failed",
            SavedWorkflowStartRejectionReason::SessionBusy => "session_busy",
            SavedWorkflowStartRejectionReason::StartFailed => "start_failed",
        }
    }
}

/// The full fault code is the prefix plus the reason (for example
/// `fault.command.savedWorkflowStartRejected.not_found`). The same family as the
/// `workflowRunResumeRejected` namespace; the constant is exported for the bootstrap to
/// concatenate and the UI to match by prefix.
pub const SAVED_WORKFLOW_START_REJECTED_FAULT_PREFIX: &str =
    "fault.command.savedWorkflowStartRejected.";

/// The rejection of `resumeWorkflowRun`: the prefix plus the port reason (`not_found`,
/// `not_resumable`, `superseded`, `already_running`, `script_missing`, `script_mismatch`,
/// `compile_failed`); `ack.message` carries the bounded diagnostics of `compile_failed`
/// (docs/dynamic-workflow/presentation.md "The run pane").
pub const WORKFLOW_RUN_RESUME_REJECTED_FAULT_PREFIX: &str =
    "fault.command.workflowRunResumeRejected.";

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_reason_parses_and_round_trips() {
        let cases = [
            SavedWorkflowStartRejectionReason::InvalidName,
            SavedWorkflowStartRejectionReason::NotFound,
            SavedWorkflowStartRejectionReason::InvalidArgs,
            SavedWorkflowStartRejectionReason::CompileFailed,
            SavedWorkflowStartRejectionReason::SessionBusy,
            SavedWorkflowStartRejectionReason::StartFailed,
        ];
        let schema = saved_workflow_start_rejection_reason_schema();
        for reason in cases {
            let value = json!(reason.as_str());
            assert_eq!(schema.parse(&value).expect("listed reason"), value);
            let typed: SavedWorkflowStartRejectionReason =
                zc_schema::typed::from_value(value.clone()).expect("typed");
            assert_eq!(typed, reason);
            assert_eq!(serde_json::to_value(typed).expect("serializes"), value);
        }
        assert!(!schema.safe_parse(&json!("not_resumable")).success);
    }

    #[test]
    fn the_fault_codes_are_prefix_plus_reason() {
        assert_eq!(
            format!(
                "{SAVED_WORKFLOW_START_REJECTED_FAULT_PREFIX}{}",
                SavedWorkflowStartRejectionReason::NotFound.as_str()
            ),
            "fault.command.savedWorkflowStartRejected.not_found"
        );
        assert_eq!(
            WORKFLOW_RUN_RESUME_REJECTED_FAULT_PREFIX,
            "fault.command.workflowRunResumeRejected."
        );
    }
}
