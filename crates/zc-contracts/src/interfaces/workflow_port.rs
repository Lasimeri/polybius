//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/workflow.port.ts`: the background
//! workflow launch boundary.
//!
//! Differences from the TypeScript:
//! - `WorkflowStartRequest extends WorkflowInput`: the input fields of the Workflow tool are the
//!   flattened `input` (`tools::workflow::WorkflowInput`); the outputs are
//!   `tools::workflow::WorkflowOutput`.
//! - `options.signal` is the `cancel` parameter; the optional methods follow lane o4's rule.
//! - Dates are epoch milliseconds, ISO strings in JSON.

use serde::{Deserialize, Serialize};
use zc_rt::CancelToken;

use super::session_port::PortError;
use super::shared::{SessionId, ToolCallId, TurnId};
use crate::tools::workflow::{WorkflowInput, WorkflowOutput};
use crate::tracing::tracer::TraceContext;

/// What [`WorkflowPort::start`] launches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStartRequest {
    /// The Workflow tool input (`WorkflowInput`).
    #[serde(flatten)]
    pub input: WorkflowInput,
    pub parent_tool_call_id: ToolCallId,
    pub session_id: SessionId,
    pub trace: TraceContext,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub working_directory: String,
    pub workspace_root: String,
}

/// `"running" | "completed" | "failed" | "cancelled" | "lost"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowTaskStatus {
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
    /// `"lost"`
    #[serde(rename = "lost")]
    Lost,
}

/// The state of a background workflow task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowTaskSnapshot {
    /// Epoch milliseconds.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::iso_date_opt"
    )]
    pub completed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The `WorkflowOutput` of the task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<WorkflowOutput>,
    pub run_id: String,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub started_at: i64,
    pub status: WorkflowTaskStatus,
    pub task_id: String,
}

/// The optional methods of [`WorkflowPort`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkflowOptionalMethod {
    GetTask,
    WaitForTask,
}

/// The background workflow launch boundary.
pub trait WorkflowPort: Send + Sync {
    /// Whether the implementation provides `method` (default: none).
    fn implements(&self, method: WorkflowOptionalMethod) -> bool {
        let _ = method;
        false
    }

    /// Launches a workflow; returns the Workflow tool output (`WorkflowOutput`).
    fn start(
        &self,
        request: &WorkflowStartRequest,
        cancel: &CancelToken,
    ) -> Result<WorkflowOutput, PortError>;

    /// Optional.
    fn get_task(&self, task_id: &str) -> Result<Option<WorkflowTaskSnapshot>, PortError> {
        let _ = task_id;
        Err(PortError::Unsupported { method: "getTask" })
    }

    /// Optional.
    fn wait_for_task(
        &self,
        task_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<WorkflowTaskSnapshot>, PortError> {
        let _ = (task_id, cancel);
        Err(PortError::Unsupported {
            method: "waitForTask",
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_start_request_carries_the_tool_input_beside_its_own_fields() {
        let value = json!({
            "name": "review",
            "args": { "target": "src" },
            "parentToolCallId": "tool_1",
            "sessionId": "sess_1",
            "trace": { "traceId": "t" },
            "workingDirectory": "/w",
            "workspaceRoot": "/w"
        });
        let request: WorkflowStartRequest = serde_json::from_value(value).expect("reads");
        assert_eq!(request.input.name.as_deref(), Some("review"));
        assert_eq!(request.input.args, Some(json!({ "target": "src" })));
        assert_eq!(request.parent_tool_call_id, "tool_1");
        assert_eq!(request.session_id, "sess_1");
        assert_eq!(
            serde_json::to_value(&request).expect("writes")["sessionId"],
            json!("sess_1")
        );
    }
}
