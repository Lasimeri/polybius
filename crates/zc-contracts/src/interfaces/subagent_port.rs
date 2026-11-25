//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/subagent.port.ts`: the child agent
//! execution boundary.
//!
//! Differences from the TypeScript:
//! - `signal` of the option objects is the `cancel` parameter; `SubagentWaitOptions` and
//!   `SubagentStopOptions` hold nothing else and become that parameter alone.
//! - `AgentBackgroundedOutput` is the `AsyncLaunched` variant of [`AgentOutput`].
//! - Optional methods follow lane o4's rule (default `PortError::Unsupported`,
//!   [`SubagentPort::implements`]); dates are epoch milliseconds, ISO strings in JSON.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zc_rt::CancelToken;

use super::session_port::PortError;
use super::shared::{SessionId, ToolCallId, TurnId};
use crate::model::invocation_context::ModelRequestDependencies;
use crate::model::model::{Model, ModelSelection};
use crate::tools::agent::AgentOutput;
use crate::tracing::tracer::TraceContext;

/// A child agent run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentRunRequest {
    pub session_id: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub parent_tool_call_id: ToolCallId,
    pub agent_type: String,
    pub description: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller_can_read_output_file: Option<bool>,
    pub working_directory: String,
    pub workspace_root: String,
    pub trace: TraceContext,
}

/// `"deny" | "allow"`: whether an overridden foreground child may move to the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SubagentBackgroundPolicy {
    /// `"deny"`
    #[serde(rename = "deny")]
    Deny,
    /// `"allow"`
    #[serde(rename = "allow")]
    Allow,
}

/// The `modelOverride` of [`SubagentRunOptions`].
#[derive(Clone)]
pub struct SubagentModelOverride {
    pub selection: ModelSelection,
    pub request_dependencies: Option<ModelRequestDependencies>,
    pub background: SubagentBackgroundPolicy,
}

/// The options of a child agent run (`signal` is the `cancel` parameter).
#[derive(Clone, Default)]
pub struct SubagentRunOptions {
    /// The immutable Model a child without an explicit model choice inherits from the parent
    /// Agent Loop.
    pub model: Option<Arc<dyn Model>>,
    /// The highest-priority Selection the Core Server gives a foreground child; each child
    /// still creates its own Model.
    pub model_override: Option<SubagentModelOverride>,
}

/// A child agent launch (extends [`SubagentRunRequest`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentLaunchRequest {
    #[serde(flatten)]
    pub run: SubagentRunRequest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_in_background: Option<bool>,
}

pub type SubagentLaunchOptions = SubagentRunOptions;

pub type SubagentStartRequest = SubagentRunRequest;

pub type SubagentStartOptions = SubagentRunOptions;

/// A message to a running child agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentSendMessageRequest {
    pub session_id: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub parent_tool_call_id: ToolCallId,
    pub to: String,
    pub summary: String,
    pub message: String,
    pub working_directory: String,
    pub workspace_root: String,
    pub trace: TraceContext,
}

pub type SubagentSendMessageOptions = SubagentRunOptions;

/// `"queued" | "steered" | "resumed_background"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SubagentSendMessageDelivery {
    /// `"queued"`
    #[serde(rename = "queued")]
    Queued,
    /// `"steered"`
    #[serde(rename = "steered")]
    Steered,
    /// `"resumed_background"`
    #[serde(rename = "resumed_background")]
    ResumedBackground,
}

/// `"success" | "failed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SubagentSendMessageStatus {
    /// `"success"`
    #[serde(rename = "success")]
    Success,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
}

/// The outcome of [`SubagentPort::send_message`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentSendMessageResult {
    pub status: SubagentSendMessageStatus,
    pub message_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<SubagentSendMessageDelivery>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_file: Option<String>,
}

/// The state of a background child agent task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SubagentTaskStatus {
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
    /// `"killed"`
    #[serde(rename = "killed")]
    Killed,
    /// `"stopped"`
    #[serde(rename = "stopped")]
    Stopped,
    /// `"lost"`
    #[serde(rename = "lost")]
    Lost,
}

/// A background child agent task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentTaskSnapshot {
    pub task_id: String,
    pub agent_id: String,
    pub agent_type: String,
    pub description: String,
    pub status: SubagentTaskStatus,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub started_at: i64,
    /// Epoch milliseconds.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::iso_date_opt"
    )]
    pub completed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_session_id: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<ToolCallId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<AgentOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notified: Option<bool>,
}

/// The optional methods of [`SubagentPort`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubagentOptionalMethod {
    Start,
    BackgroundTask,
    GetTask,
    WaitForTask,
    StopTask,
    SendMessage,
}

/// The child agent execution boundary.
pub trait SubagentPort: Send + Sync {
    /// Whether the implementation provides `method` (default: none).
    fn implements(&self, method: SubagentOptionalMethod) -> bool {
        let _ = method;
        false
    }

    fn launch(
        &self,
        request: &SubagentLaunchRequest,
        options: &SubagentLaunchOptions,
        cancel: &CancelToken,
    ) -> Result<AgentOutput, PortError>;

    fn run(
        &self,
        request: &SubagentRunRequest,
        options: &SubagentRunOptions,
        cancel: &CancelToken,
    ) -> Result<AgentOutput, PortError>;

    /// Optional. Returns the `AsyncLaunched` form of [`AgentOutput`] (`AgentBackgroundedOutput`).
    fn start(
        &self,
        request: &SubagentStartRequest,
        options: &SubagentStartOptions,
        cancel: &CancelToken,
    ) -> Result<AgentOutput, PortError> {
        let _ = (request, options, cancel);
        Err(PortError::Unsupported { method: "start" })
    }

    /// Optional.
    fn background_task(&self, task_id: &str) -> Result<Option<SubagentTaskSnapshot>, PortError> {
        let _ = task_id;
        Err(PortError::Unsupported {
            method: "backgroundTask",
        })
    }

    /// Optional.
    fn get_task(&self, task_id: &str) -> Result<Option<SubagentTaskSnapshot>, PortError> {
        let _ = task_id;
        Err(PortError::Unsupported { method: "getTask" })
    }

    /// Optional.
    fn wait_for_task(
        &self,
        task_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<SubagentTaskSnapshot>, PortError> {
        let _ = (task_id, cancel);
        Err(PortError::Unsupported {
            method: "waitForTask",
        })
    }

    /// Optional.
    fn stop_task(
        &self,
        task_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<SubagentTaskSnapshot>, PortError> {
        let _ = (task_id, cancel);
        Err(PortError::Unsupported { method: "stopTask" })
    }

    /// Optional.
    fn send_message(
        &self,
        request: &SubagentSendMessageRequest,
        options: &SubagentSendMessageOptions,
        cancel: &CancelToken,
    ) -> Result<SubagentSendMessageResult, PortError> {
        let _ = (request, options, cancel);
        Err(PortError::Unsupported {
            method: "sendMessage",
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn launch_requests_flatten_the_run_request() {
        let value = json!({
            "sessionId": "sess_1",
            "parentToolCallId": "tool_1",
            "agentType": "Explore",
            "description": "d",
            "prompt": "p",
            "workingDirectory": "/w",
            "workspaceRoot": "/w",
            "trace": { "traceId": "t" },
            "runInBackground": true
        });
        let request: SubagentLaunchRequest = serde_json::from_value(value.clone()).expect("reads");
        assert_eq!(request.run_in_background, Some(true));
        assert_eq!(request.run.agent_type, "Explore");
        assert_eq!(serde_json::to_value(&request).expect("writes"), value);
    }
}
