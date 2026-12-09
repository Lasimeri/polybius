//! Port of `apps/zcode-cli/packages/core/src/subagent/completion-notification.ts` (60 lines).
//!
//! The `<task-notification>` text a background subagent's finalizer queues for its parent:
//! `formatTaskNotification` of `runtime-task/notification.ts` with a `local_agent` task and a
//! summary of the form `Agent <type> task "<description>" <status>.`, to which a failed run
//! appends its (non-blank) error.

use zc_contracts::model::index::ModelUsage;

use crate::runtime_task::notification::{TaskNotificationInput, format_task_notification};
use crate::runtime_task::registry::{RuntimeTaskType, RuntimeTaskUsageSnapshot};

/// `LocalAgentTaskNotificationStatus`: `"completed" | "failed" | "stopped"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocalAgentTaskNotificationStatus {
    /// `"completed"`.
    Completed,
    /// `"failed"`.
    Failed,
    /// `"stopped"`.
    Stopped,
}

impl LocalAgentTaskNotificationStatus {
    /// The original's string value.
    pub fn as_str(self) -> &'static str {
        match self {
            LocalAgentTaskNotificationStatus::Completed => "completed",
            LocalAgentTaskNotificationStatus::Failed => "failed",
            LocalAgentTaskNotificationStatus::Stopped => "stopped",
        }
    }
}

/// `LocalAgentTaskNotificationInput`.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalAgentTaskNotificationInput {
    /// `agentId`.
    pub agent_id: String,
    /// `agentType`.
    pub agent_type: String,
    /// `description`.
    pub description: String,
    /// `error?`.
    pub error: Option<String>,
    /// `outputFile`.
    pub output_file: String,
    /// `parentToolCallId`.
    pub parent_tool_call_id: String,
    /// `result?`.
    pub result: Option<String>,
    /// `status`.
    pub status: LocalAgentTaskNotificationStatus,
    /// `totalDurationMs?`.
    pub total_duration_ms: Option<i64>,
    /// `totalTokens?`.
    pub total_tokens: Option<i64>,
    /// `totalToolUseCount?`.
    pub total_tool_use_count: Option<i64>,
    /// `usage?`.
    pub usage: Option<ModelUsage>,
}

/// `formatLocalAgentTaskNotification`.
pub fn format_local_agent_task_notification(input: &LocalAgentTaskNotificationInput) -> String {
    let mut notification = TaskNotificationInput::new(
        input.agent_id.clone(),
        RuntimeTaskType::LocalAgent,
        input.status.as_str(),
        format_local_agent_notification_summary(input),
    );
    notification.agent_id = Some(input.agent_id.clone());
    notification.description = Some(input.description.clone());
    notification.error = input.error.clone();
    notification.output_file = Some(input.output_file.clone());
    notification.result = input.result.clone();
    notification.subagent_type = Some(input.agent_type.clone());
    notification.tool_use_id = Some(input.parent_tool_call_id.clone());
    // The original always passes a usage object (its fields possibly undefined).
    notification.usage = Some(RuntimeTaskUsageSnapshot {
        duration_ms: input.total_duration_ms.map(|value| value as f64),
        model_usage: input.usage,
        tool_use_count: input.total_tool_use_count.map(|value| value as f64),
        total_tokens: input.total_tokens.map(|value| value as f64),
    });
    format_task_notification(&notification)
}

/// `formatLocalAgentNotificationSummary`.
fn format_local_agent_notification_summary(input: &LocalAgentTaskNotificationInput) -> String {
    let summary = format!(
        "Agent {} task \"{}\" {}.",
        input.agent_type,
        input.description,
        input.status.as_str()
    );
    // A failed summary keeps its prefix and appends the same reason the <error> block carries;
    // completed and stopped texts are unchanged.
    let error = match (&input.error, input.status) {
        (Some(error), LocalAgentTaskNotificationStatus::Failed) if !js_trim(error).is_empty() => {
            Some(error)
        }
        _ => None,
    };
    match error {
        Some(error) => format!("{summary} {error}"),
        None => summary,
    }
}

/// `String.prototype.trim`: JS white space and line terminators.
fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(status: LocalAgentTaskNotificationStatus) -> LocalAgentTaskNotificationInput {
        LocalAgentTaskNotificationInput {
            agent_id: "a-1".to_string(),
            agent_type: "explore".to_string(),
            description: "Find <x> & y".to_string(),
            error: None,
            output_file: "/out/a-1.md".to_string(),
            parent_tool_call_id: "call-9".to_string(),
            result: None,
            status,
            total_duration_ms: None,
            total_tokens: None,
            total_tool_use_count: None,
            usage: None,
        }
    }

    const HEAD: &str = "<task-notification>\n<task-id>a-1</task-id>\n<tool-use-id>call-9</tool-use-id>\n<output-file>/out/a-1.md</output-file>\n";
    const SUMMARY: &str = "<summary>Agent explore task &quot;Find &lt;x&gt; &amp; y&quot;";

    // Every expected text is the output of lanes/t8/step12_probe.ts.
    #[test]
    fn completed_texts_match_the_original() {
        let mut input = base(LocalAgentTaskNotificationStatus::Completed);
        input.result = Some("done <ok>".to_string());
        assert_eq!(
            format_local_agent_task_notification(&input),
            format!(
                "{HEAD}<status>completed</status>\n{SUMMARY} completed.</summary>\n<result>done &lt;ok&gt;</result>\n</task-notification>"
            )
        );
        input.result = Some("r".to_string());
        input.total_duration_ms = Some(1234);
        input.total_tokens = Some(5678);
        input.total_tool_use_count = Some(3);
        input.usage = Some(ModelUsage {
            input_tokens: Some(10),
            output_tokens: Some(20),
            total_tokens: Some(30),
            ..ModelUsage::default()
        });
        assert_eq!(
            format_local_agent_task_notification(&input),
            format!(
                "{HEAD}<status>completed</status>\n{SUMMARY} completed.</summary>\n<result>r</result>\n<usage><subagent_tokens>5678</subagent_tokens><tool_uses>3</tool_uses><duration_ms>1234</duration_ms></usage>\n</task-notification>"
            )
        );
    }

    #[test]
    fn failed_and_stopped_texts_match_the_original() {
        let mut input = base(LocalAgentTaskNotificationStatus::Failed);
        input.error = Some("boom \"x\"".to_string());
        assert_eq!(
            format_local_agent_task_notification(&input),
            format!(
                "{HEAD}<status>failed</status>\n{SUMMARY} failed. boom &quot;x&quot;</summary>\n<error>boom &quot;x&quot;</error>\n</task-notification>"
            )
        );
        input.error = Some("   ".to_string());
        assert_eq!(
            format_local_agent_task_notification(&input),
            format!(
                "{HEAD}<status>failed</status>\n{SUMMARY} failed.</summary>\n<error>   </error>\n</task-notification>"
            )
        );
        let mut input = base(LocalAgentTaskNotificationStatus::Stopped);
        input.error = Some("ignored in summary".to_string());
        assert_eq!(
            format_local_agent_task_notification(&input),
            format!(
                "{HEAD}<status>stopped</status>\n{SUMMARY} stopped.</summary>\n<error>ignored in summary</error>\n</task-notification>"
            )
        );
    }
}
