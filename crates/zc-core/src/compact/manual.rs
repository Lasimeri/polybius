//! Port of `apps/zcode-cli/packages/core/src/compact/manual.ts`: the messages a compaction
//! summarizes, whether there is enough to compact, the token estimate, and the boundary payload
//! of a finished compaction.
//!
//! Differences: lengths are JavaScript lengths (UTF-16 units); a tool call's input is a JSON
//! value, so `JSON.stringify` cannot fail and the `"{}"` fallback applies only to `null`
//! (`input ?? {}`). `createCompactBoundaryId` takes the uuid maker as an option, the default is
//! `zc_contracts`' random uuid.

use serde_json::Value;
use zc_contracts::compact::index::{
    CompactBoundaryPayload, CompactPhase, CompactPreservedSegment, CompactReason,
    CompactSummarySource, CompactTrigger,
};
use zc_contracts::events::session_events::random_uuid;
use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::model::index::{
    ModelMessageContent, ModelMessageContentBlock, model_message_content_block_to_text,
    model_message_content_to_text,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_shared::usage_stats::ESTIMATED_TOKEN_CHAR_DIVISOR;

use super::rounds::group_by_assistant_started_rounds;

const EMPTY_TOOL_CALL_INPUT_JSON: &str = "{}";

/// One tool call of an assistant message (`CompactModelMessage["toolCalls"][number]`).
#[derive(Debug, Clone, PartialEq)]
pub struct CompactToolCall {
    /// The tool.
    pub name: String,
    /// Its input.
    pub input: Value,
}

/// `CompactModelMessage`: what compaction reads of a provider message.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactModelMessage {
    /// `system`, `user`, `assistant` or `tool`.
    pub role: String,
    /// The content.
    pub content: ModelMessageContent,
    /// An assistant message's tool calls, kept outside the content.
    pub tool_calls: Option<Vec<CompactToolCall>>,
}

/// `TokenUsageLike`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsageLike {
    /// Input tokens.
    pub input_tokens: Option<i64>,
    /// Output tokens.
    pub output_tokens: Option<i64>,
    /// Total tokens.
    pub total_tokens: Option<i64>,
    /// Reasoning tokens.
    pub reasoning_tokens: Option<i64>,
    /// Cache reads.
    pub cache_read_tokens: Option<i64>,
    /// Cache writes.
    pub cache_write_tokens: Option<i64>,
}

/// `BuildManualCompactBoundaryInput`.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildManualCompactBoundaryInput {
    /// Deferred tools discovered before the compaction.
    pub pre_compact_discovered_tools: Option<Vec<String>>,
    /// The automatic threshold the compaction ran under.
    pub auto_compact_threshold: Option<i64>,
    /// `compact_<uuid>`.
    pub boundary_id: String,
    /// Why.
    pub compact_reason: Option<CompactReason>,
    /// The user's instructions of `/compact <instructions>`.
    pub custom_instructions: Option<String>,
    /// Messages kept verbatim.
    pub kept_message_count: Option<i64>,
    /// The last message the summary covers.
    pub last_summarized_message_id: Option<MessageId>,
    /// Where in the turn.
    pub phase: Option<CompactPhase>,
    /// The summary answer's total tokens.
    pub post_compact_token_count: Option<i64>,
    /// The kept segment.
    pub preserved_segment: Option<CompactPreservedSegment>,
    /// The estimate before.
    pub pre_compact_token_count: i64,
    /// Messages the summary covers.
    pub summarized_message_count: i64,
    /// The summary message.
    pub summary_message_id: MessageId,
    /// The turn's trace.
    pub trace_context: TraceContext,
    /// What started it (manual when absent).
    pub trigger: Option<CompactTrigger>,
    /// The estimate after.
    pub true_post_compact_token_count: Option<i64>,
    /// The estimate after is still above the threshold.
    pub will_retrigger_next_turn: Option<bool>,
}

/// How often a summary request that is too long is retried with less history.
pub const MAX_COMPACT_PROMPT_TOO_LONG_RETRIES: i64 = 3;
/// The user message in front of a history whose oldest rounds were dropped for a retry.
pub const COMPACT_PROMPT_TOO_LONG_RETRY_MARKER: &str =
    "[earlier conversation truncated for compaction retry]";
/// The error text when the summary request stays too long.
pub const COMPACT_PROMPT_TOO_LONG_USER_MESSAGE: &str = "Conversation too long to compact automatically. Try /compact again after narrowing the active context.";

/// `getMessagesToSummarize`: every message outside the context prefix.
pub fn get_messages_to_summarize(messages: &[CompactModelMessage]) -> Vec<CompactModelMessage> {
    messages
        .iter()
        .filter(|message| !is_context_prefix_message(message))
        .cloned()
        .collect()
}

/// `hasEnoughMessagesToCompact`: two assistant-started rounds and one assistant message
/// outside the context prefix.
pub fn has_enough_messages_to_compact(messages: &[CompactModelMessage]) -> bool {
    let messages_to_summarize = get_messages_to_summarize(messages);
    group_messages_by_compact_round(&messages_to_summarize).len() >= 2
        && messages_to_summarize
            .iter()
            .any(|message| message.role == "assistant")
}

/// `buildManualCompactBoundary`.
pub fn build_manual_compact_boundary(
    input: &BuildManualCompactBoundaryInput,
) -> CompactBoundaryPayload {
    CompactBoundaryPayload {
        boundary_id: input.boundary_id.clone(),
        trigger: input.trigger.unwrap_or(CompactTrigger::Manual),
        phase: input.phase,
        compact_reason: input.compact_reason,
        summary_source: Some(CompactSummarySource::Model),
        pre_compact_token_count: input.pre_compact_token_count,
        post_compact_token_count: input.post_compact_token_count,
        true_post_compact_token_count: input.true_post_compact_token_count,
        auto_compact_threshold: input.auto_compact_threshold,
        will_retrigger_next_turn: input.will_retrigger_next_turn,
        summarized_message_count: input.summarized_message_count,
        kept_message_count: Some(input.kept_message_count.unwrap_or(0)),
        last_summarized_message_id: input.last_summarized_message_id.clone(),
        preserved_segment: input.preserved_segment.clone(),
        summary_message_ids: vec![input.summary_message_id.clone()],
        attachment_message_ids: None,
        hook_result_message_ids: None,
        pre_compact_discovered_tools: input.pre_compact_discovered_tools.clone(),
        custom_instructions: Some(input.custom_instructions.is_some()),
        trace_id: input.trace_context.trace_id.clone(),
        turn_id: input.trace_context.turn_id.clone(),
        span_id: None,
        parent_span_id: None,
    }
}

/// `estimateMessageTokens`: per message, the JavaScript length of its content (reasoning
/// included) plus every tool call's name and JSON input, divided by 3 and rounded up.
/// Assistant tool calls live outside the content; without them a large tool input sent to the
/// provider would count 0 in the automatic compaction and the preflight.
pub fn estimate_message_tokens(messages: &[CompactModelMessage]) -> i64 {
    let divisor = ESTIMATED_TOKEN_CHAR_DIVISOR as usize;
    messages
        .iter()
        .map(|message| {
            let mut characters = zc_json::utf16::len(
                &model_message_content_to_token_estimate_text(&message.content),
            );
            for tool_call in message.tool_calls.iter().flatten() {
                characters += zc_json::utf16::len(&tool_call.name)
                    + zc_json::utf16::len(&stringify_tool_call_input_for_token_estimate(
                        &tool_call.input,
                    ));
            }
            characters.div_ceil(divisor) as i64
        })
        .sum()
}

fn stringify_tool_call_input_for_token_estimate(input: &Value) -> String {
    if input.is_null() {
        return EMPTY_TOOL_CALL_INPUT_JSON.to_string();
    }
    zc_json::stringify::to_string(input)
}

/// `modelMessageContentToText` hides reasoning (the visible text); the estimate measures the
/// provider context, so it keeps reasoning, without changing that function's other users.
fn model_message_content_to_token_estimate_text(content: &ModelMessageContent) -> String {
    match content {
        ModelMessageContent::Text(text) => text.clone(),
        ModelMessageContent::Blocks(blocks) => blocks
            .iter()
            .map(|block| match block {
                ModelMessageContentBlock::Reasoning(block) => block.text.clone(),
                other => model_message_content_block_to_text(other),
            })
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
    }
}

fn is_context_prefix_message(message: &CompactModelMessage) -> bool {
    message.role == "system"
        || (message.role == "user"
            && model_message_content_to_text(&message.content)
                .trim_start_matches(zc_json::number::is_js_whitespace)
                .starts_with("<system-reminder>"))
}

fn group_messages_by_compact_round(
    messages: &[CompactModelMessage],
) -> Vec<Vec<CompactModelMessage>> {
    group_by_assistant_started_rounds(messages, |message| Some(message.role.as_str()), None)
}

/// `getUsageTotalTokens`: the total, else input (cache reads plus writes when absent) plus
/// output.
pub fn get_usage_total_tokens(usage: Option<&TokenUsageLike>) -> i64 {
    let input_tokens = usage
        .and_then(|usage| usage.input_tokens)
        .unwrap_or_else(|| {
            usage.and_then(|usage| usage.cache_read_tokens).unwrap_or(0)
                + usage
                    .and_then(|usage| usage.cache_write_tokens)
                    .unwrap_or(0)
        });
    usage
        .and_then(|usage| usage.total_tokens)
        .unwrap_or_else(|| input_tokens + usage.and_then(|usage| usage.output_tokens).unwrap_or(0))
}

/// `createCompactBoundaryId`: `compact_<uuid>`.
pub fn create_compact_boundary_id(random: Option<&dyn Fn() -> String>) -> String {
    let uuid = random.map_or_else(random_uuid, |random| random());
    format!("compact_{uuid}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_contracts::model::index::{ModelReasoningContentBlock, ModelTextContentBlock};

    fn text(role: &str, text: &str) -> CompactModelMessage {
        CompactModelMessage {
            role: role.to_string(),
            content: ModelMessageContent::Text(text.to_string()),
            tool_calls: None,
        }
    }

    fn blocks(role: &str, blocks: Vec<ModelMessageContentBlock>) -> CompactModelMessage {
        CompactModelMessage {
            role: role.to_string(),
            content: ModelMessageContent::Blocks(blocks),
            tool_calls: None,
        }
    }

    fn reasoning(text: &str) -> ModelMessageContentBlock {
        ModelMessageContentBlock::Reasoning(ModelReasoningContentBlock {
            text: text.to_string(),
            provider_options: None,
        })
    }

    /// The probe's `P.estimate`: {"all":29,"one":10,"enough":true,"enoughUserOnly":false}.
    #[test]
    fn the_estimate_equals_the_probe() {
        let two = [
            text("user", &"x".repeat(30)),
            CompactModelMessage {
                tool_calls: Some(vec![CompactToolCall {
                    name: "Read".to_string(),
                    input: serde_json::json!({ "file_path": "/a" }),
                }]),
                ..text("assistant", &"y".repeat(31))
            },
            text("tool", "zzz"),
        ];
        assert_eq!(estimate_message_tokens(&two), 29);
        assert_eq!(estimate_message_tokens(&two[..1]), 10);
        assert!(has_enough_messages_to_compact(&two));
        assert!(!has_enough_messages_to_compact(&two[..1]));
    }

    /// compact-policy.test.ts "counts reasoning blocks in the local fallback estimate".
    #[test]
    fn reasoning_counts_in_the_estimate() {
        assert_eq!(
            estimate_message_tokens(&[blocks("assistant", vec![reasoning(&"r".repeat(40))])]),
            14
        );
        let mixed = blocks(
            "assistant",
            vec![
                ModelMessageContentBlock::Text(ModelTextContentBlock {
                    text: "text".to_string(),
                }),
                reasoning("think"),
            ],
        );
        assert_eq!(estimate_message_tokens(&[mixed]), 4);
        let null_input = CompactModelMessage {
            tool_calls: Some(vec![CompactToolCall {
                name: "Ab".to_string(),
                input: Value::Null,
            }]),
            ..text("assistant", "")
        };
        assert_eq!(estimate_message_tokens(&[null_input]), 2);
    }

    #[test]
    fn the_context_prefix_is_not_summarized() {
        let messages = [
            text("system", "s"),
            text("user", "  <system-reminder>\nctx\n</system-reminder>"),
            text("user", "q"),
            text("assistant", "a"),
        ];
        let kept = get_messages_to_summarize(&messages);
        assert_eq!(kept.len(), 2);
        // [q] and [a] are two rounds (the probe's `enough.prefixAndOne` is true).
        assert!(has_enough_messages_to_compact(&messages));
        assert!(!has_enough_messages_to_compact(&messages[..3]));
    }

    #[test]
    fn usage_totals_and_boundary_ids() {
        assert_eq!(get_usage_total_tokens(None), 0);
        let usage = TokenUsageLike {
            input_tokens: Some(900),
            output_tokens: Some(40),
            ..TokenUsageLike::default()
        };
        assert_eq!(get_usage_total_tokens(Some(&usage)), 940);
        let cached = TokenUsageLike {
            cache_read_tokens: Some(3),
            cache_write_tokens: Some(4),
            output_tokens: Some(5),
            ..TokenUsageLike::default()
        };
        assert_eq!(get_usage_total_tokens(Some(&cached)), 12);
        let total = TokenUsageLike {
            total_tokens: Some(7),
            ..usage
        };
        assert_eq!(get_usage_total_tokens(Some(&total)), 7);
        let fixed = || "u-1".to_string();
        assert_eq!(create_compact_boundary_id(Some(&fixed)), "compact_u-1");
        assert!(create_compact_boundary_id(None).starts_with("compact_"));
    }

    #[test]
    fn the_boundary_payload_keeps_the_original_fields() {
        let boundary = build_manual_compact_boundary(&BuildManualCompactBoundaryInput {
            pre_compact_discovered_tools: Some(Vec::new()),
            auto_compact_threshold: None,
            boundary_id: "compact_b".to_string(),
            compact_reason: Some(CompactReason::UserRequested),
            custom_instructions: Some("x".to_string()),
            kept_message_count: None,
            last_summarized_message_id: Some("msg_last".to_string()),
            phase: Some(CompactPhase::StandaloneTurn),
            post_compact_token_count: Some(940),
            preserved_segment: None,
            pre_compact_token_count: 6_013,
            summarized_message_count: 9,
            summary_message_id: "msg_summary".to_string(),
            trace_context: TraceContext {
                trace_id: "trace_t".to_string(),
                query_id: None,
                span_id: None,
                parent_span_id: None,
                parent_id: None,
                session_id: None,
                turn_id: Some("turn_t".to_string()),
                attributes: None,
            },
            trigger: None,
            true_post_compact_token_count: Some(6_085),
            will_retrigger_next_turn: None,
        });
        // The values of the probe's A3 boundary (key order is the store's concern).
        assert_eq!(boundary.trigger, CompactTrigger::Manual);
        assert_eq!(boundary.summary_source, Some(CompactSummarySource::Model));
        assert_eq!(boundary.kept_message_count, Some(0));
        assert_eq!(boundary.custom_instructions, Some(true));
        assert_eq!(boundary.summary_message_ids, ["msg_summary"]);
        assert_eq!(boundary.pre_compact_discovered_tools, Some(Vec::new()));
        assert_eq!(
            (boundary.trace_id.as_str(), boundary.turn_id.as_deref()),
            ("trace_t", Some("turn_t"))
        );
        assert_eq!(boundary.will_retrigger_next_turn, None);
    }
}
