//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/coordinator-response.port.ts`: the
//! boundary through which a child agent answers its coordinator.

use serde::{Deserialize, Serialize};

use super::shared::ToolCallId;
use crate::tracing::tracer::TraceContext;

/// A child's response to its coordinator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoordinatorResponseRequest {
    pub child_tool_call_id: ToolCallId,
    pub summary: String,
    pub message: String,
    pub trace: TraceContext,
}

/// `"success" | "failed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CoordinatorResponseStatus {
    /// `"success"`
    #[serde(rename = "success")]
    Success,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
}

/// The outcome of [`CoordinatorResponsePort::respond`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoordinatorResponseResult {
    pub status: CoordinatorResponseStatus,
    pub response_id: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The coordinator response boundary.
pub trait CoordinatorResponsePort: Send + Sync {
    /// The child session, agent and parent identity are bound by the port's closure; the model
    /// cannot override the routing. The synchronous return makes sure the response command is
    /// in the parent's queue before the child's tool result can complete.
    fn respond(&self, request: CoordinatorResponseRequest) -> CoordinatorResponseResult;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn results_cross_json() {
        let value = json!({ "status": "failed", "responseId": "r1", "message": "m", "error": "e" });
        let result: CoordinatorResponseResult =
            serde_json::from_value(value.clone()).expect("reads");
        assert_eq!(result.status, CoordinatorResponseStatus::Failed);
        assert_eq!(serde_json::to_value(&result).expect("writes"), value);
    }
}
