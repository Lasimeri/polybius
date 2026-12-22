//! Port of `apps/zcode-cli/packages/tui/src/app-model-streaming.ts`: a `model_streaming` event
//! (reasoning, text, tool call preparation, finish) as transcript and status changes.
//!
//! The original's handler bag (`assistantMessageIdsByToolCallId`, `setLiveModelText`,
//! `setMessages`, `setStatus`) is the [`SessionEventHandlers`] the reducer is given.

use serde_json::{Map, Value};

use crate::app_events::{SessionEventHandlers, SetStateAction};
use crate::app_transcript_stream::{
    append_streaming_text_delta, append_streaming_thought_delta, mark_streaming_message_complete,
    mark_streaming_thought_complete,
};
use crate::state::string_field;

/// Applies one `model_streaming` payload.
pub fn apply_model_streaming_event(
    payload: &Map<String, Value>,
    handlers: &mut dyn SessionEventHandlers,
) {
    let kind = string_field(payload, "kind");
    let delta = string_field(payload, "delta").unwrap_or("").to_string();
    let assistant_message_id = string_field(payload, "assistantMessageId").map(str::to_string);
    match kind {
        Some("reasoning_start") => {
            handlers.set_status("Streaming model reasoning...".to_string());
        }
        Some("reasoning_delta") => {
            if let Some(id) = assistant_message_id {
                handlers.set_messages(SetStateAction::Update(Box::new(move |current| {
                    append_streaming_thought_delta(current, &id, &delta)
                })));
            }
            handlers.set_status("Streaming model reasoning...".to_string());
        }
        Some("reasoning_end") => {
            if let Some(id) = assistant_message_id {
                handlers.set_messages(SetStateAction::Update(Box::new(move |current| {
                    mark_streaming_thought_complete(current, &id)
                })));
            }
            handlers.set_status("Model reasoning received.".to_string());
        }
        Some("tool_call") => {
            remember_streaming_tool_message(payload, handlers);
            handlers.set_status(format!(
                "Tool {} pending.",
                string_field(payload, "toolName").unwrap_or("tool")
            ));
        }
        Some("tool_input_start" | "tool_input_delta" | "tool_input_end") => {
            // provider tool-input deltas are JSON arguments for a future tool call, not
            // assistant text.
            handlers.set_status(format!(
                "Preparing tool {}...",
                string_field(payload, "toolName").unwrap_or("tool")
            ));
        }
        _ if kind == Some("text_delta") || (kind.is_none() && !delta.is_empty()) => {
            if let Some(id) = assistant_message_id {
                // a global live text buffer renders below tool rows; assistant-scoped deltas
                // keep text/tool/text in the provider's original transcript order.
                handlers.set_messages(SetStateAction::Update(Box::new(move |current| {
                    append_streaming_text_delta(current, &id, &delta)
                })));
            } else {
                handlers.set_live_model_text(SetStateAction::Update(Box::new(move |current| {
                    format!("{current}{delta}")
                })));
            }
            handlers.set_status("Streaming model response...".to_string());
        }
        Some("finish") => {
            if let Some(id) = assistant_message_id {
                handlers.set_messages(SetStateAction::Update(Box::new(move |current| {
                    mark_streaming_message_complete(current, &id)
                })));
            }
            handlers.set_status("Model response received.".to_string());
        }
        _ => {}
    }
}

fn remember_streaming_tool_message(
    payload: &Map<String, Value>,
    handlers: &mut dyn SessionEventHandlers,
) {
    if let (Some(tool_call_id), Some(assistant_message_id)) = (
        string_field(payload, "toolCallId"),
        string_field(payload, "assistantMessageId"),
    ) {
        handlers
            .assistant_message_ids_by_tool_call_id()
            .insert(tool_call_id.to_string(), assistant_message_id.to_string());
    }
}
