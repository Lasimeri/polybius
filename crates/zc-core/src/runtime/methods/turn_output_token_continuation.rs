//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-output-token-continuation.ts`:
//! what the turn loop does when a response ends at the output token limit (up to three
//! continuation requests with a fixed prompt, then an error).
//!
//! Ported: the prompt and error texts, the limit, `classifyOutputTokenContinuation` and
//! `isOutputTokenLimitFinishReason`. Not ported yet: the functions over the runtime's request
//! entries and message history (`appendTurnRequestEntries`, `commitAssistantToTurnRequest` and
//! the rest), which need the agent runtime; the chat screen's loop keeps its history as reply
//! parts and appends the continuation prompt itself.

/// The user message of a continuation request.
pub const OUTPUT_TOKEN_CONTINUE_PROMPT: &str = "Output token limit hit. Resume directly \u{2014} no apology, no recap of what you were doing. Pick up mid-thought if that is where the cut happened. Break remaining work into smaller pieces.";

/// The error after the continuations are used up.
pub const OUTPUT_TOKEN_LIMIT_ERROR_MESSAGE: &str =
    "The model's response exceeded the output token maximum.";

/// Continuation requests per turn.
pub const MAX_OUTPUT_TOKEN_CONTINUATIONS: u32 = 3;

const OUTPUT_LIMIT_RAW_REASONS: [&str; 3] = [
    "max_tokens",
    "max_output_tokens",
    "model_context_window_exceeded",
];

/// What to do about a response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutputTokenContinuationDecision {
    /// Send a continuation request.
    Continue,
    /// The continuations are used up.
    Exhausted,
    /// Not an output limit stop.
    None,
}

/// The decision for a response with `tool_call_count` tool calls after `continuation_count`
/// continuations.
pub fn classify_output_token_continuation(
    finish_reason: Option<&str>,
    raw_finish_reason: Option<&str>,
    tool_call_count: usize,
    continuation_count: u32,
) -> OutputTokenContinuationDecision {
    if tool_call_count > 0 || !is_output_token_limit_finish_reason(finish_reason, raw_finish_reason)
    {
        return OutputTokenContinuationDecision::None;
    }
    if continuation_count < MAX_OUTPUT_TOKEN_CONTINUATIONS {
        OutputTokenContinuationDecision::Continue
    } else {
        OutputTokenContinuationDecision::Exhausted
    }
}

/// True for `length` and for the raw output-limit reasons. A successful response with
/// `model_context_window_exceeded` is a continuation by design: generation filled the window,
/// which is not an input that was too large.
pub fn is_output_token_limit_finish_reason(
    finish_reason: Option<&str>,
    raw_finish_reason: Option<&str>,
) -> bool {
    finish_reason == Some("length")
        || OUTPUT_LIMIT_RAW_REASONS.contains(&raw_finish_reason.unwrap_or(""))
}

/// The original's functions over the runtime's request entries and message history (lane t11).
///
/// Differences from the TypeScript: `state.entries = [...state.entries, ...entries]` is an
/// in-place `extend`; `commitAssistantToTurnRequest` takes the loop state and the runtime
/// separately, the message history is written under one lock.
pub mod on_runtime {
    use zc_contracts::model::index::ModelReasoningContentBlock;

    /// `hasAssistantReasoningContent(reasoning)`: text, or at least one provider option.
    pub fn has_assistant_reasoning_content(reasoning: &ModelReasoningContentBlock) -> bool {
        !reasoning.text.is_empty()
            || reasoning
                .provider_options
                .as_ref()
                .is_some_and(|options| !options.is_empty())
    }

    pub use unverified::*;

    mod unverified {
        use super::has_assistant_reasoning_content;
        use crate::agent::message_history::{
            MessageHistoryInput, MessageModelIdentity, RuntimeMessageEntry,
            RuntimeMessageQueryScope, ToolCallInput, count_context_prefix_messages,
            create_runtime_assistant_entry, create_runtime_user_entry,
        };
        use crate::runtime::agent_runtime::AgentRuntime;
        use crate::runtime::helpers::tool_result::to_token_usage_info;
        use crate::runtime::methods::turn_loop_state::{RegularTurnLoopState, TurnRequestState};
        use crate::runtime::types::RuntimeModelTextResult;
        use zc_contracts::model::index::ModelMessageContent;

        use super::super::OUTPUT_TOKEN_CONTINUE_PROMPT;

        /// `createOutputTokenContinuationEntry()`.
        fn create_output_token_continuation_entry() -> RuntimeMessageEntry {
            let mut entry = create_runtime_user_entry(
                ModelMessageContent::Text(OUTPUT_TOKEN_CONTINUE_PROMPT.to_string()),
                None,
            );
            entry.query_scope = Some(RuntimeMessageQueryScope::OutputTokenContinuation);
            RuntimeMessageEntry::Message(entry)
        }

        /// `isOutputTokenContinuationEntry(entry)`.
        fn is_output_token_continuation_entry(entry: &RuntimeMessageEntry) -> bool {
            match entry {
                RuntimeMessageEntry::Attachment(_) => false,
                RuntimeMessageEntry::Message(message) => {
                    message.query_scope == Some(RuntimeMessageQueryScope::OutputTokenContinuation)
                }
            }
        }

        /// `filterOutputTokenContinuationEntries(entries)`.
        pub fn filter_output_token_continuation_entries(
            entries: &[RuntimeMessageEntry],
        ) -> Vec<RuntimeMessageEntry> {
            if !entries.iter().any(is_output_token_continuation_entry) {
                return entries.to_vec();
            }
            entries
                .iter()
                .filter(|entry| !is_output_token_continuation_entry(entry))
                .cloned()
                .collect()
        }

        fn prefix_count(entries: &[RuntimeMessageEntry]) -> usize {
            let inputs: Vec<MessageHistoryInput> = entries
                .iter()
                .map(|entry| MessageHistoryInput::Entry(Box::new(entry.clone())))
                .collect();
            count_context_prefix_messages(&inputs)
        }

        /// `preserveCanonicalContextPrefix(currentCanonicalEntries, turnLocalEntries)`.
        pub fn preserve_canonical_context_prefix(
            current_canonical_entries: &[RuntimeMessageEntry],
            turn_local_entries: &[RuntimeMessageEntry],
        ) -> Vec<RuntimeMessageEntry> {
            // A configuration refresh replaces the canonical prefix at once while the recovery
            // chain still holds the atomic turn's old prefix; only the converted conversation
            // tail is committed.
            let canonical =
                prefix_count(current_canonical_entries).min(current_canonical_entries.len());
            let local = prefix_count(turn_local_entries).min(turn_local_entries.len());
            current_canonical_entries[..canonical]
                .iter()
                .chain(turn_local_entries[local..].iter())
                .cloned()
                .collect()
        }

        /// `appendTurnRequestEntries(state, entries)`.
        pub fn append_turn_request_entries(
            state: &mut TurnRequestState,
            entries: &[RuntimeMessageEntry],
        ) {
            if entries.is_empty() {
                return;
            }
            state.entries.extend_from_slice(entries);
        }

        /// `commitTurnRequestEntries(runtime, state, entries)`.
        pub fn commit_turn_request_entries(
            runtime: &AgentRuntime,
            state: &mut TurnRequestState,
            entries: &[RuntimeMessageEntry],
        ) {
            if entries.is_empty() {
                return;
            }
            runtime.lock().message_history.add_entries(entries);
            append_turn_request_entries(state, entries);
        }

        /// `commitAssistantToTurnRequest(runtime, state, result, toolCalls)`.
        pub fn commit_assistant_to_turn_request(
            runtime: &AgentRuntime,
            state: &mut RegularTurnLoopState,
            result: &RuntimeModelTextResult,
            tool_calls: Option<&[ToolCallInput]>,
        ) -> bool {
            let reasoning: Option<Vec<_>> = result.reasoning.as_ref().map(|blocks| {
                blocks
                    .iter()
                    .filter(|block| has_assistant_reasoning_content(block))
                    .cloned()
                    .collect()
            });
            let has_assistant_content = !state.model_response.is_empty()
                || reasoning.as_ref().is_some_and(|r| !r.is_empty())
                || tool_calls.is_some_and(|calls| !calls.is_empty());
            if !has_assistant_content {
                return false;
            }
            // The provider's result metadata may name another model; the assistant is
            // attributed to the model the turn is bound to.
            let model_ref = MessageModelIdentity {
                provider_id: state.model.provider_id().clone(),
                model_id: state.model.model_id().clone(),
            };
            let tokens = to_token_usage_info(Some(&result.usage));
            let entry = RuntimeMessageEntry::Message(create_runtime_assistant_entry(
                &state.model_response,
                tool_calls,
                reasoning.as_deref(),
                Some(&model_ref),
                Some(&tokens),
            ));
            commit_turn_request_entries(runtime, &mut state.turn_request_state, &[entry]);
            true
        }

        /// `appendOutputTokenContinuation(state)`.
        pub fn append_output_token_continuation(state: &mut TurnRequestState) {
            append_turn_request_entries(state, &[create_output_token_continuation_entry()]);
            state.output_token_continuation_count += 1;
        }

        /// `completeOutputTokenRecovery(state)`.
        pub fn complete_output_token_recovery(state: &mut TurnRequestState) {
            state.output_token_continuation_count = 0;
        }

        /// `finishOutputTokenRecovery(state)`.
        pub fn finish_output_token_recovery(state: &mut TurnRequestState) {
            complete_output_token_recovery(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pinned by `lanes/t11/continuation_probe.ts` (run 2026-12-08):
    /// `hasAssistantReasoningContent [false,true,false,true,true]`.
    #[test]
    fn reasoning_counts_with_text_or_a_provider_option() {
        use zc_contracts::model::index::ModelReasoningContentBlock;
        use zc_json::value::{Map, Value};
        let block = |text: &str, options: Option<Map<String, Value>>| {
            let mut value = zc_json::value::json!({ "text": text });
            if let Some(options) = options {
                value["providerOptions"] = Value::Object(options);
            }
            serde_json::from_value::<ModelReasoningContentBlock>(value).expect("block")
        };
        let mut signed = Map::new();
        signed.insert(
            "anthropic".into(),
            zc_json::value::json!({ "signature": "s" }),
        );
        let cases = [
            block("", None),
            block("a", None),
            block("", Some(Map::new())),
            block("", Some(signed)),
            block("x", Some(Map::new())),
        ];
        let got: Vec<bool> = cases
            .iter()
            .map(on_runtime::has_assistant_reasoning_content)
            .collect();
        assert_eq!(got, [false, true, false, true, true]);
    }

    #[test]
    fn length_stops_continue_three_times_unless_tools_were_called() {
        use OutputTokenContinuationDecision as Decision;
        let cases = [
            (Some("length"), None, 0, 0, Decision::Continue),
            (Some("other"), Some("max_tokens"), 0, 2, Decision::Continue),
            (Some("length"), None, 0, 3, Decision::Exhausted),
            (Some("length"), None, 1, 0, Decision::None),
            (Some("stop"), Some("stop"), 0, 0, Decision::None),
        ];
        for (finish, raw, tools, count, expected) in cases {
            assert_eq!(
                classify_output_token_continuation(finish, raw, tools, count),
                expected
            );
        }
    }
}
