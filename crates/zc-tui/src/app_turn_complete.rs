//! Port of `apps/zcode-cli/packages/tui/src/app-turn-complete.ts`: what `turn_complete` changes:
//! usage and cache figures, and the response as a fallback transcript row.
//!
//! The React setters are the methods of [`SessionEventHandlers`].

use serde_json::{Map, Value};

use crate::app_event_data::{cache_stats_from_payload, usage_from_payload};
use crate::app_events::{SessionEventHandlers, SetStateAction};
use crate::app_model::{Message, MessageRole};
use crate::app_transcript_stream::projected_transcript_has_response;
use crate::state::string_field;

/// `turn_complete` carries the authoritative `response`; it is added only when the transcript
/// does **not** show that text yet.
///
/// Why: a turn driven by a notification has no `submitPrompt` and so no `applyResult` that
/// appends the result. Mostly the streaming events have drawn the text already, but a turn with
/// only tool calls, or whose stream broke off with an error, leaves no text: then this fallback
/// is the only source of the answer.
///
/// Why it never writes twice: the criterion is the **content**, not the timing.
/// `projectedTranscriptHasResponse` guards `appendAgentResult` too, so whichever side adds the
/// text first, the other sees it present and skips (idempotent by content, as with event id
/// deduplication). The symmetry needs the added message to carry `streamProjected: true` itself,
/// because the guard only scans projected messages; `transcriptText` falls back to `content` for
/// a message without parts, so no parts are made up.
pub fn apply_turn_complete_fallback_response(
    payload: &Map<String, Value>,
    handlers: &mut dyn SessionEventHandlers,
) {
    let Some(response) = string_field(payload, "response") else {
        return;
    };
    if response
        .trim_matches(zc_json::number::is_js_whitespace)
        .is_empty()
    {
        return;
    }
    let response = response.to_string();
    handlers.set_messages(SetStateAction::Update(Box::new(move |current| {
        if projected_transcript_has_response(&current, &response) {
            return current;
        }
        let mut next = current;
        next.push(Message {
            content: response,
            id: None,
            parts: None,
            role: MessageRole::Agent,
            stream_projected: Some(true),
            streaming: None,
            timeline: None,
        });
        next
    })));
}

/// The turn's usage and cache figures, when the payload carries them.
pub fn apply_turn_complete_event(
    payload: &Map<String, Value>,
    handlers: &mut dyn SessionEventHandlers,
) {
    if let Some(turn_usage) = usage_from_payload(payload) {
        handlers.set_usage(SetStateAction::Value(Some(turn_usage)));
    }
    if let Some(cache_stats) = cache_stats_from_payload(payload) {
        handlers.set_cache_stats(SetStateAction::Value(Some(cache_stats)));
    }
}
