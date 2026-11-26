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

#[cfg(test)]
mod tests {
    use super::*;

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
