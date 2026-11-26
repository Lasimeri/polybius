//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-lineage.ts`: how the lineage
//! fields are read: the two narrow readers the reducer uses when it carries `resumedFrom` /
//! `supersededBy` and the stop reason over from a progress payload. It is a file of its own
//! because the reducer itself hit oxlint's 400-line limit.

use serde_json::Value;

use super::workflow_runs::WorkflowRunStopReason;

/// A run id field on the payload: only a non-empty string counts as present.
pub fn read_run_id_field(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// The stop reason on the payload: anything outside the allow list (a new word an old CLI does
/// not know, or a damaged payload) reads as absent instead of dropping the whole frame.
pub fn read_workflow_run_stop_reason(value: Option<&Value>) -> Option<WorkflowRunStopReason> {
    match value {
        Some(Value::String(_)) => value
            .cloned()
            .and_then(|value| serde_json::from_value(value).ok()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn readers_accept_only_known_values() {
        assert_eq!(
            read_run_id_field(Some(&json!("r1"))),
            Some("r1".to_string())
        );
        assert_eq!(read_run_id_field(Some(&json!(""))), None);
        assert_eq!(read_run_id_field(Some(&json!(1))), None);
        assert_eq!(read_run_id_field(None), None);
        assert_eq!(
            read_workflow_run_stop_reason(Some(&json!("superseded"))),
            Some(WorkflowRunStopReason::Superseded)
        );
        assert_eq!(read_workflow_run_stop_reason(Some(&json!("later"))), None);
        assert_eq!(read_workflow_run_stop_reason(Some(&json!(null))), None);
    }
}
