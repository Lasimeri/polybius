//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/subagent-messages.ts` (part): how a
//! child's response to its coordinator (RespondToCoordinator) is worded for the parent's model.
//!
//! Ported: `formatSubagentMessage`. Not ported here: `enqueueSubagentMessage` (the runtime
//! command `subagent-message` with its branch generation and priority `next`) and
//! `persistSubagentMessageCommand` (the synthetic user notice of source `subagent_message`). The
//! chat screen has no runtime command queue: its parent session keeps a queue of formatted texts
//! (`polybius::chat_subagent::SubagentMessages`), which the parent's running turn takes before
//! its next request (presentation `subagent_reply_steer`) and which starts a turn by itself while
//! no turn runs (presentation `subagent_reply`); saving that notice is lane t2's store.
//!
//! Every expected value in the tests is pinned by lanes/t3/respond_probe.ts.
//!
//! Lane t5 (ninth run) adds the original's `enqueueSubagentMessage` and
//! `persistSubagentMessageCommand` over the runtime in the inner module `on_runtime`, written
//! whole (lane t12 lifted its gates); the screen's code above is unchanged.

use crate::runtime_task::notification::escape_xml;

/// What `formatSubagentMessage` reads of a response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentMessageText<'a> {
    /// The child's agent id.
    pub agent_id: &'a str,
    /// The child's agent type (`general-purpose`, `Explore`, ...).
    pub agent_type: &'a str,
    /// The response's summary.
    pub summary: &'a str,
    /// The response.
    pub message: &'a str,
}

/// `formatSubagentMessage`: the `<subagent-message>` block, every value escaped as XML.
pub fn format_subagent_message(input: &SubagentMessageText<'_>) -> String {
    [
        "<subagent-message>".to_string(),
        format!("<agent-id>{}</agent-id>", escape_xml(input.agent_id)),
        format!("<agent-type>{}</agent-type>", escape_xml(input.agent_type)),
        format!("<summary>{}</summary>", escape_xml(input.summary)),
        format!("<message>{}</message>", escape_xml(input.message)),
        "</subagent-message>".to_string(),
    ]
    .join("\n")
}

/// The original's two runtime functions over `runtime: &AgentRuntime` (lane t5, ninth run),
/// beside the screen's core above; each reaches [`format_subagent_message`], never a copy.
/// Lane t12 un-gated the module and its last statement (the queue call).
pub mod on_runtime {
    use serde_json::{Map, Value, json};
    use zc_contracts::interfaces::session_store_port::{
        MessageVisibility, SyntheticUserMessageSource,
    };
    use zc_contracts::interfaces::shared::MessageId;
    use zc_contracts::model::index::ModelMessageContent;
    use zc_contracts::tracing::tracer::trace_context_to_log_context;
    use zc_rt::Clock;

    use super::{SubagentMessageText, format_subagent_message};
    use crate::agent::runtime_input_presentation::runtime_input_metadata;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::command_queue::{
        RuntimeCommand, RuntimeCommandBase, RuntimeCommandPriority, SubagentMessageRuntimeCommand,
        SubagentMessageSource, create_runtime_command_id,
    };
    use crate::runtime::deps::create_message_id;
    use crate::runtime::internal_turn_methods::PersistSyntheticUserNoticeForSessionOptions;
    use crate::runtime::methods::context::ensure_context_initialized;
    use crate::runtime::methods::message_persistence::persist_synthetic_user_notice_for_session;
    use crate::runtime::methods::runtime_command_queue::enqueue_runtime_command;
    use crate::runtime::types::{EnqueueSubagentMessageInput, RuntimeError};

    /// Adds the trace's log context to `fields` (`...traceContextToLogContext(trace)` first).
    fn log_fields(trace: &zc_contracts::tracing::tracer::TraceContext, fields: Value) -> Value {
        let mut merged = match serde_json::to_value(trace_context_to_log_context(trace)) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        };
        if let Value::Object(fields) = fields {
            merged.extend(fields);
        }
        Value::Object(merged)
    }

    /// `enqueueSubagentMessage(input)`: a response of a stale branch is dropped (logged);
    /// otherwise the command `subagent-message` (priority `next`) joins the queue.
    pub fn enqueue_subagent_message(runtime: &AgentRuntime, input: EnqueueSubagentMessageInput) {
        let (branch_generation, current_branch_generation, logger, queue_size, now) = {
            let internal = runtime.lock();
            (
                internal
                    .runtime_task_registry
                    .get(&input.agent_id)
                    .and_then(|task| task.branch_generation)
                    .unwrap_or(internal.branch_generation),
                internal.branch_generation,
                internal.logger.clone(),
                internal.runtime_command_queue.size(),
                zc_rt::SystemClock::new().wall_ms(),
            )
        };
        if branch_generation != current_branch_generation {
            if let Some(logger) = &logger {
                logger.debug(
                    "Dropped stale-branch subagent response",
                    Some(
                        &serde_json::from_value(log_fields(
                            &input.trace_context,
                            json!({
                                "agentId": input.agent_id,
                                "branchGeneration": branch_generation,
                                "currentBranchGeneration": current_branch_generation,
                                "event": "subagent.response.stale_branch_dropped",
                                "module": "core.runtime",
                                "responseId": input.response_id,
                            }),
                        ))
                        .unwrap_or_default(),
                    ),
                );
            }
            return;
        }
        let text = format_subagent_message(&SubagentMessageText {
            agent_id: &input.agent_id,
            agent_type: &input.agent_type,
            summary: &input.summary,
            message: &input.message,
        });
        let command = SubagentMessageRuntimeCommand {
            base: RuntimeCommandBase {
                off_peak_execution_id: None,
                created_at: now,
                id: create_runtime_command_id(),
                priority: RuntimeCommandPriority::Next,
                trace_context: input.trace_context.clone(),
            },
            // The runtime counts generations as `i64`, the command as `u64`; both start at 0.
            branch_generation: u64::try_from(branch_generation).unwrap_or_default(),
            source: SubagentMessageSource::SubagentMessage,
            response_id: input.response_id.clone(),
            agent_id: input.agent_id.clone(),
            agent_type: input.agent_type.clone(),
            child_session_id: input.child_session_id.to_string(),
            child_tool_call_id: input.child_tool_call_id.clone(),
            parent_tool_call_id: input
                .parent_tool_call_id
                .clone()
                .filter(|id| !id.is_empty()),
            summary: input.summary.clone(),
            message_length: zc_json::utf16::len(&input.message) as u64,
            text,
        };
        if let Some(logger) = &logger {
            logger.debug(
                "Subagent response enqueued into runtime command queue",
                Some(
                    &serde_json::from_value(log_fields(
                        &command.base.trace_context,
                        json!({
                            "agentId": command.agent_id,
                            "commandId": command.base.id,
                            "event": "subagent.response.runtime_enqueued",
                            "messageLength": command.message_length,
                            "module": "core.runtime",
                            "queueSize": queue_size + 1,
                            "responseId": command.response_id,
                            "summary": zc_json::utf16::slice(&command.summary, 0, 200),
                        }),
                    ))
                    .unwrap_or_default(),
                ),
            );
        }
        enqueue_runtime_command(runtime, RuntimeCommand::SubagentMessage(Box::new(command)));
    }

    /// `persistSubagentMessageCommand(command, midTurn = false)` (R-T11-2's signature).
    pub fn persist_subagent_message_command(
        runtime: &AgentRuntime,
        command: &SubagentMessageRuntimeCommand,
        mid_turn: bool,
    ) -> Result<MessageId, RuntimeError> {
        ensure_context_initialized(runtime, &command.base.trace_context, None)?;
        let message_id = create_message_id(None);
        let input_presentation = if mid_turn {
            "subagent_reply_steer"
        } else {
            "subagent_reply"
        };
        let session_id = {
            let mut internal = runtime.lock();
            internal.message_history.add_user(
                ModelMessageContent::Text(command.text.clone()),
                runtime_input_metadata(&json!(input_presentation)),
            );
            internal.session_id.clone()
        };
        let mut subagent_message = Map::new();
        subagent_message.insert("responseId".to_string(), json!(command.response_id));
        subagent_message.insert("agentId".to_string(), json!(command.agent_id));
        subagent_message.insert("agentType".to_string(), json!(command.agent_type));
        subagent_message.insert(
            "childSessionId".to_string(),
            json!(command.child_session_id),
        );
        subagent_message.insert(
            "childToolCallId".to_string(),
            json!(command.child_tool_call_id),
        );
        if let Some(parent_tool_call_id) = command
            .parent_tool_call_id
            .as_ref()
            .filter(|id| !id.is_empty())
        {
            subagent_message.insert("parentToolCallId".to_string(), json!(parent_tool_call_id));
        }
        let mut metadata = Map::new();
        metadata.insert("inputPresentation".to_string(), json!(input_presentation));
        metadata.insert(
            "subagentMessage".to_string(),
            Value::Object(subagent_message),
        );
        persist_synthetic_user_notice_for_session(
            runtime,
            PersistSyntheticUserNoticeForSessionOptions {
                message_id: message_id.clone(),
                session_id,
                source: SyntheticUserMessageSource::SubagentMessage,
                text: command.text.clone(),
                trace_context: command.base.trace_context.clone(),
                metadata: Some(metadata),
                visibility: Some(MessageVisibility::ModelOnly),
            },
        )?;
        Ok(message_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_response_is_a_subagent_message_block_with_escaped_values() {
        // respond_probe.ts `F.parent.2.tail` (the agent id stands for the probe's `<ID>`).
        assert_eq!(
            format_subagent_message(&SubagentMessageText {
                agent_id: "agent_1",
                agent_type: "general-purpose",
                summary: "Halfway",
                message: "Found <two> files & more.",
            }),
            "<subagent-message>\n<agent-id>agent_1</agent-id>\n<agent-type>general-purpose</agent-type>\n<summary>Halfway</summary>\n<message>Found &lt;two&gt; files &amp; more.</message>\n</subagent-message>"
        );
    }

    /// An event sink that records the type of every event it sees.
    struct RecordingSink(std::sync::Mutex<Vec<String>>);

    impl zc_contracts::interfaces::session_port::SessionEventSink for RecordingSink {
        fn on_session_event(&self, event: &zc_contracts::events::session_events::SessionEvent) {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(format!("{:?}", event.type_));
        }
    }

    #[test]
    fn a_persisted_subagent_message_is_a_tagged_user_entry_and_no_event_without_a_store() {
        use crate::runtime::agent_runtime::test_support::{test_deps, test_runtime_with};
        use crate::runtime::command_queue::{
            RuntimeCommandBase, RuntimeCommandPriority, SubagentMessageRuntimeCommand,
            SubagentMessageSource,
        };
        use crate::runtime::types::AgentRuntimeConfig;
        use std::sync::Arc;

        // lanes/t12/messages_probe.ts: `idle.*` (midTurn false, empty parentToolCallId) and
        // `mid.*` (midTurn true): id `msg_..`, 4 entries, the last one below, no event.
        for (mid_turn, presentation) in [(false, "subagent_reply"), (true, "subagent_reply_steer")]
        {
            let sink = Arc::new(RecordingSink(std::sync::Mutex::new(Vec::new())));
            let mut deps = test_deps();
            deps.event_sink = Some(sink.clone());
            let runtime = test_runtime_with(AgentRuntimeConfig::default(), deps);
            let command = SubagentMessageRuntimeCommand {
                base: RuntimeCommandBase {
                    off_peak_execution_id: None,
                    created_at: 0,
                    id: "cmd_1".to_string(),
                    priority: RuntimeCommandPriority::Next,
                    trace_context: serde_json::from_value(serde_json::json!({
                        "traceId": "trace_1"
                    }))
                    .expect("a trace of one id parses"),
                },
                branch_generation: 0,
                source: SubagentMessageSource::SubagentMessage,
                response_id: "response_1".to_string(),
                agent_id: "agent_1".to_string(),
                agent_type: "Explore".to_string(),
                child_session_id: "sess_child".to_string(),
                child_tool_call_id: "call_child".to_string(),
                parent_tool_call_id: Some(if mid_turn { "call_parent" } else { "" }.to_string()),
                summary: "S".to_string(),
                message_length: 1,
                text: "T".to_string(),
            };
            let id = on_runtime::persist_subagent_message_command(&runtime, &command, mid_turn)
                .expect("the command persists");
            assert!(id.to_string().starts_with("msg_"), "{id}");
            let entries = runtime.lock().message_history.to_runtime_entries();
            assert_eq!(entries.len(), 4);
            assert_eq!(
                serde_json::to_value(entries.last().expect("an entry")).expect("serializes"),
                serde_json::json!({
                    "message": { "role": "user", "content": "T" },
                    "metadata": { "source": "legacy_synthetic", "inputPresentation": presentation },
                })
            );
            assert_eq!(
                *sink.0.lock().unwrap_or_else(|p| p.into_inner()),
                Vec::<String>::new()
            );
        }
    }
}
