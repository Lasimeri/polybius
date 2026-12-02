//! Port of `apps/zcode-cli/packages/core/src/subagent/runner.ts`, in part: what SendMessage to a
//! local agent answers (`sendMessageToLocalAgent`'s texts and records): the pending message made
//! from the request (`createRuntimeTaskPendingMessage`), the success for each delivery
//! (`createSendMessageSuccess`) and the failure (`createSendMessageFailure`) with the refusal
//! texts; and the tools a profile's launch allows (`resolveAllowedTools`, BRIEF-17).
//!
//! Not ported here: the runner itself (the port's launch, run, start, task lookups, stop, the
//! delivery to a running agent, the resume of an ended one, the background completion and its
//! files, the watchdog). The chat screen runs subagents without a ported `AgentRuntime`; its port
//! (`polybius::chat_subagent::ScreenSubagentPort`) does that work with these records.
//!
//! Every expected value in the tests is pinned by lanes/t3/message_texts_probe.ts (`send.*`) and
//! lanes/t3/send_message_probe.ts (`R.sendResult`).

use zc_contracts::interfaces::subagent_port::{
    SubagentSendMessageDelivery, SubagentSendMessageRequest, SubagentSendMessageResult,
    SubagentSendMessageStatus, SubagentTaskStatus,
};

use crate::runtime_task::registry::{
    RuntimeTaskPendingMessage, RuntimeTaskPendingMessageOrigin, RuntimeTaskSnapshot,
};
use crate::subagent::profile::{AgentProfile, is_built_in_explore_agent_profile};
use crate::subagent::tool_policy::filter_subagent_child_tool_names;

/// `SendMessage was aborted for <to>.` (the call was cancelled before it started).
pub fn send_message_aborted_text(to: &str) -> String {
    format!("SendMessage was aborted for {to}.")
}

/// `No active local_agent task found for target <to>.` (no task, or not a local agent).
pub fn no_local_agent_task_text(to: &str) -> String {
    format!("No active local_agent task found for target {to}.")
}

/// `Cannot resume local agent <id>: profile <type> is unavailable.`
pub fn profile_unavailable_text(agent_id: &str, agent_type: &str) -> String {
    format!("Cannot resume local agent {agent_id}: profile {agent_type} is unavailable.")
}

/// `Cannot resume local agent <id>: missing child session id.`
pub fn missing_child_session_text(agent_id: &str) -> String {
    format!("Cannot resume local agent {agent_id}: missing child session id.")
}

/// A task's status as the original prints it (`completed`, `killed`, ...).
pub fn task_status_text(status: SubagentTaskStatus) -> &'static str {
    match status {
        SubagentTaskStatus::Running => "running",
        SubagentTaskStatus::Completed => "completed",
        SubagentTaskStatus::Failed => "failed",
        SubagentTaskStatus::Cancelled => "cancelled",
        SubagentTaskStatus::Killed => "killed",
        SubagentTaskStatus::Stopped => "stopped",
        SubagentTaskStatus::Lost => "lost",
    }
}

/// `msg_<uuid>`, the id of a message to an agent.
pub fn create_send_message_id() -> String {
    format!("msg_{}", zc_libs::ids::uuid_v4())
}

/// `createRuntimeTaskPendingMessage`: the request as a meta message from the coordinator's call,
/// queued at `queued_at` (epoch ms).
pub fn create_runtime_task_pending_message(
    request: &SubagentSendMessageRequest,
    queued_at: i64,
) -> RuntimeTaskPendingMessage {
    RuntimeTaskPendingMessage {
        id: create_send_message_id(),
        is_meta: Some(true),
        message: request.message.clone(),
        origin: Some(RuntimeTaskPendingMessageOrigin {
            tool_call_id: Some(request.parent_tool_call_id.clone()),
        }),
        queued_at,
        summary: Some(request.summary.clone()),
        trace_context: Some(request.trace.clone()),
    }
}

/// `createSendMessageSuccess(task, message, delivery)`: the model's text for `delivery`; a
/// resumed agent names `task`'s (old) status and output file.
pub fn create_send_message_success(
    task: &RuntimeTaskSnapshot,
    message_id: &str,
    delivery: SubagentSendMessageDelivery,
) -> SubagentSendMessageResult {
    let agent_id = &task.agent_id;
    let provider_message = match delivery {
        SubagentSendMessageDelivery::Queued => {
            format!("Message queued for delivery to {agent_id} at its next tool round.")
        }
        SubagentSendMessageDelivery::ResumedBackground => format!(
            "Agent \"{agent_id}\" was stopped ({}); resumed it in the background with your message. You'll be notified when it finishes. Output: {}",
            task_status_text(task.status),
            task.output_file.as_deref().unwrap_or("undefined"),
        ),
        SubagentSendMessageDelivery::Steered => {
            format!("Message {message_id} was sent to its active turn for local agent {agent_id}.")
        }
    };
    SubagentSendMessageResult {
        status: SubagentSendMessageStatus::Success,
        message_id: message_id.to_string(),
        delivery: Some(delivery),
        message: Some(provider_message),
        error: None,
        agent_id: Some(agent_id.clone()),
        task_id: Some(task.task_id.clone()),
        output_file: task.output_file.clone(),
    }
}

/// `createSendMessageFailure(request, error)`: a failed result under a new message id.
pub fn create_send_message_failure(to: &str, error: &str) -> SubagentSendMessageResult {
    SubagentSendMessageResult {
        status: SubagentSendMessageStatus::Failed,
        message_id: create_send_message_id(),
        delivery: None,
        message: Some(error.to_string()),
        error: Some(error.to_string()),
        agent_id: Some(to.to_string()),
        task_id: None,
        output_file: None,
    }
}

/// `resolveAllowedTools`: the tools a launch of `profile` allows: the built-in Explore's allowed
/// tools (`explore_allowed`, the port's `getAllowedTools`), else the profile's list (none: an
/// empty list, which the runtime reads as "inherit every tool"); `Skill` added when the profile
/// preloads skills and does not disallow it; never the plan tools or a disallowed tool.
pub fn resolve_allowed_tools(profile: &AgentProfile, explore_allowed: &[&str]) -> Vec<String> {
    let mut base: Vec<String> = if is_built_in_explore_agent_profile(profile) {
        explore_allowed
            .iter()
            .map(|name| name.to_string())
            .collect()
    } else {
        profile.tools.clone().unwrap_or_default()
    };
    let disallowed = profile.disallowed_tools.as_deref().unwrap_or_default();
    if profile
        .skills
        .as_ref()
        .is_some_and(|skills| !skills.is_empty())
        && !disallowed.iter().any(|name| name == "Skill")
    {
        base.push("Skill".to_string());
    }
    filter_subagent_child_tool_names(&base, profile.disallowed_tools.as_deref())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_contracts::tracing::tracer::TraceContext;

    use super::*;
    use crate::runtime_task::registry::RuntimeTaskType;

    fn task(id: &str, status: SubagentTaskStatus, output_file: &str) -> RuntimeTaskSnapshot {
        let mut task = RuntimeTaskSnapshot::new(id, RuntimeTaskType::LocalAgent, 0);
        task.agent_id = id.to_string();
        task.status = status;
        task.output_file = Some(output_file.to_string());
        task
    }

    /// The result as JSON with the random message id replaced (the probe prints `<MSG>`).
    fn json_of(result: &SubagentSendMessageResult) -> Value {
        let mut value = serde_json::to_value(result).expect("json");
        let id = value["messageId"].as_str().expect("id").to_string();
        assert!(id.starts_with("msg_") && id.len() == 40, "{id}");
        value["messageId"] = json!("<MSG>");
        if let Some(text) = value["message"].as_str() {
            value["message"] = json!(text.replace(&id, "<MSG>"));
        }
        value
    }

    /// lanes/t3/message_texts_probe.ts `send.agent_q`, `send.agent_s`, `send.agent_p`,
    /// `send.agent_c`, `send.bash_1`, `send.aborted`; lanes/t3/send_message_probe.ts
    /// `R.sendResult` (the resumed text).
    #[test]
    fn the_results_are_the_originals() {
        let queued = create_send_message_success(
            &task("agent_q", SubagentTaskStatus::Running, "/o/q.txt"),
            &create_send_message_id(),
            SubagentSendMessageDelivery::Queued,
        );
        assert_eq!(
            json_of(&queued),
            json!({"status":"success","messageId":"<MSG>","delivery":"queued","agentId":"agent_q","taskId":"agent_q","outputFile":"/o/q.txt","message":"Message queued for delivery to agent_q at its next tool round."})
        );
        let steered = create_send_message_success(
            &task("agent_s", SubagentTaskStatus::Running, "/o/s.txt"),
            &create_send_message_id(),
            SubagentSendMessageDelivery::Steered,
        );
        assert_eq!(
            json_of(&steered),
            json!({"status":"success","messageId":"<MSG>","delivery":"steered","agentId":"agent_s","taskId":"agent_s","outputFile":"/o/s.txt","message":"Message <MSG> was sent to its active turn for local agent agent_s."})
        );
        let resumed = create_send_message_success(
            &task(
                "agent_r",
                SubagentTaskStatus::Completed,
                "/a/agent_r/output.txt",
            ),
            &create_send_message_id(),
            SubagentSendMessageDelivery::ResumedBackground,
        );
        assert_eq!(
            resumed.message.as_deref(),
            Some(
                "Agent \"agent_r\" was stopped (completed); resumed it in the background with your message. You'll be notified when it finishes. Output: /a/agent_r/output.txt"
            )
        );
        for (to, error) in [
            (
                "agent_p",
                profile_unavailable_text("agent_p", "missing-type"),
            ),
            ("agent_c", missing_child_session_text("agent_c")),
            ("bash_1", no_local_agent_task_text("bash_1")),
            ("agent_s", send_message_aborted_text("agent_s")),
        ] {
            assert_eq!(
                json_of(&create_send_message_failure(to, &error)),
                json!({"status":"failed","messageId":"<MSG>","agentId":to,"error":error,"message":error})
            );
        }
        assert_eq!(
            profile_unavailable_text("agent_p", "missing-type"),
            "Cannot resume local agent agent_p: profile missing-type is unavailable."
        );
        assert_eq!(
            missing_child_session_text("agent_c"),
            "Cannot resume local agent agent_c: missing child session id."
        );
        assert_eq!(
            no_local_agent_task_text("agent_none"),
            "No active local_agent task found for target agent_none."
        );
        assert_eq!(
            send_message_aborted_text("agent_s"),
            "SendMessage was aborted for agent_s."
        );
    }

    /// lanes/t3/message_texts_probe.ts `send.agent_q.pending`.
    #[test]
    fn the_pending_message_is_a_meta_message_from_the_coordinators_call() {
        let request = SubagentSendMessageRequest {
            session_id: "sess_parent".to_string(),
            turn_id: None,
            parent_tool_call_id: "call_send".to_string(),
            to: "agent_q".to_string(),
            summary: "Sum".to_string(),
            message: "Msg".to_string(),
            working_directory: "/w".to_string(),
            workspace_root: "/w".to_string(),
            trace: TraceContext {
                trace_id: "t".to_string(),
                query_id: None,
                span_id: None,
                parent_span_id: None,
                parent_id: None,
                session_id: None,
                turn_id: None,
                attributes: None,
            },
        };
        let message = create_runtime_task_pending_message(&request, 7);
        assert!(message.id.starts_with("msg_") && message.id.len() == 40);
        assert_eq!(message.is_meta, Some(true));
        assert_eq!(message.message, "Msg");
        assert_eq!(
            message.origin,
            Some(RuntimeTaskPendingMessageOrigin {
                tool_call_id: Some("call_send".to_string())
            })
        );
        assert_eq!(message.queued_at, 7);
        assert_eq!(message.summary.as_deref(), Some("Sum"));
        assert_eq!(message.trace_context, Some(request.trace.clone()));
    }
}
