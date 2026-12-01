//! Context compaction on the chat screen: when a long conversation is summarized and the calls
//! the screen makes (lanes/t2/STATUS.md "Brief 6" is the design, "Brief 10" the build).
//!
//! The original's rules come from zc-core (`compact::{policy, manual, prompt}`,
//! `runtime::helpers::compact_selection`, `runtime::methods::compact_active`); this file adapts
//! them to the screen's provider messages (`zc_aisdk::prompt::ModelMessage`) and holds what the
//! original keeps in its runtime and its terminal interface:
//! - [`parse_compact_command`]: the TUI's `compactCommandFromText` (app-compact-timeline.ts)
//!   followed by the core's `parseCompactCommand` (runtime/helpers/commands.ts).
//! - [`context_window`], [`auto_threshold`]: the window (the `--context-window` option, else the
//!   server's `n_ctx`, else 200,000) and the automatic threshold. Recorded deviation (D6.1): a
//!   threshold below half the window becomes half the window (the original's formula gives 0
//!   for an 8,192 window, which would compact before every request).
//! - [`context_tokens`]: `buildProviderUsageTokenOverride` and `persistedTokenUsageBaseline`
//!   (methods/compact.ts, agent/message-history-usage.ts): the latest answer's usage plus the
//!   estimate of what follows it, else the estimate.
//! - [`CompactPolicy`]: the session's consecutive failures (circuit breaker, `autoCompact
//!   ConsecutiveFailures`) and the turn's rapid-refill tracking (turn-loop-state.ts), and
//!   `autoCompactIfNeeded`'s decision.
//! - [`is_context_overflow`]: `isModelContextExceededError` on the endpoint's error.
//! - [`separator_row`]: `CompactTimelineRow` (app-transcript-components.tsx) with the en-US copy
//!   (zc-i18n `transcript.compact`, copied: polybius does not depend on zc-i18n).
//!
//! Not here yet (lanes/t2/STATUS.md "Brief 10"): the screen's `compact(...)` host (the summary
//! request through zc-aisdk, the rows through `chat_store`).

use std::sync::OnceLock;

use serde_json::Value;
use zc_aisdk::prompt::{
    AssistantContentPart, Content, ModelMessage, ToolContentPart, UserContentPart,
};
use zc_aisdk::types::ToolResultOutput;
use zc_contracts::compact::index::CompactTimelineStatus;
use zc_contracts::model::index::{
    ModelMessageContent, ModelMessageContentBlock, ModelReasoningContentBlock,
    ModelTextContentBlock,
};
use zc_core::compact::manual::{CompactModelMessage, CompactToolCall, estimate_message_tokens};
use zc_core::compact::policy::{
    AutoCompactDecisionReason, AutoCompactPolicyConfig, AutoCompactTokenOverride,
    AutoCompactTokenSource, DEFAULT_COMPACT_CONTEXT_WINDOW, get_auto_compact_threshold,
    should_auto_compact,
};
use zc_core::runtime::methods::compact_summary_model_request::{
    CompactRequestError, is_model_context_exceeded_error,
};
use zc_regex::JsRegex;

/// The status text while a compaction runs (`compacting`).
pub const COMPACTING_STATUS: &str = "Compressing context...";
/// The status text after a compaction (`compacted`).
pub const COMPACTED_STATUS: &str = "Conversation compacted.";
/// The status text after a failed compaction (`compact_failed`).
pub const COMPACT_FAILED_STATUS: &str = "Context compression failed.";

/// A compaction fewer than this many finished tool batches after the previous one is a rapid
/// refill (`RAPID_REFILL_TOOL_TURN_THRESHOLD`).
pub const RAPID_REFILL_TOOL_TURN_THRESHOLD: u32 = 3;
/// The third rapid refill in a row fails the turn (`MAX_CONSECUTIVE_RAPID_REFILLS`).
pub const MAX_CONSECUTIVE_RAPID_REFILLS: u32 = 3;

/// `/compact [instructions]` and `/compress [instructions]`: `None` for any other line, else the
/// instructions (`None` when there are none). The TUI maps both commands, case-insensitively and
/// after any whitespace, to `/compact <instructions>`; the core then takes the trimmed
/// instructions.
pub fn parse_compact_command(line: &str) -> Option<Option<String>> {
    static COMMAND: OnceLock<JsRegex> = OnceLock::new();
    let regex = COMMAND.get_or_init(|| {
        JsRegex::new(r"^\/(?:compact|compress)(?:\s+([\s\S]*))?$", "iu")
            .expect("the pattern is a valid expression")
    });
    let captures = regex.captures(js_trim(line))?;
    let instructions = captures
        .get(1)
        .map(|text| js_trim(text.as_str()).to_string())
        .filter(|text| !text.is_empty());
    Some(instructions)
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// The window compaction works against: the `--context-window` option, else the server's
/// `n_ctx`, else 200,000.
pub fn context_window(option: Option<u64>, server_n_ctx: Option<u64>) -> u64 {
    option
        .or(server_n_ctx)
        .filter(|window| *window > 0)
        .unwrap_or(DEFAULT_COMPACT_CONTEXT_WINDOW as u64)
}

/// The value of `--context-window N` / `POLYBIUS_CONTEXT_WINDOW`: a positive whole number of
/// tokens (decimal digits, surrounding whitespace ignored).
pub fn parse_context_window_option(text: &str) -> Result<u64, String> {
    let digits = js_trim(text);
    match digits.parse::<u64>() {
        Ok(window) if window > 0 && digits.bytes().all(|b| b.is_ascii_digit()) => Ok(window),
        _ => Err(format!(
            "--context-window wants a positive whole number of tokens, not \"{digits}\""
        )),
    }
}

fn policy_config(window: u64, max_output: Option<u64>) -> AutoCompactPolicyConfig {
    AutoCompactPolicyConfig {
        context_window: Some(window as i64),
        max_output_tokens: max_output.map(|tokens| tokens as i64),
        ..AutoCompactPolicyConfig::default()
    }
}

/// The automatic threshold of a window (unknown: 200,000) and the output limit (`--max-tokens`,
/// unknown: 32,000): window - min(output, 21,000) - 13,000, at least half the window (D6.1).
pub fn auto_threshold(window: Option<u64>, max_output: Option<u64>) -> u64 {
    let window = window
        .filter(|window| *window > 0)
        .unwrap_or(DEFAULT_COMPACT_CONTEXT_WINDOW as u64);
    let original = get_auto_compact_threshold(&policy_config(window, max_output)).max(0) as u64;
    original.max(window / 2)
}

/// The provider messages as compaction measures them: one message per tool result, an
/// assistant's tool calls outside its content, reasoning kept (the screen sends no media; image
/// and file parts are not counted).
pub fn compact_messages(messages: &[ModelMessage]) -> Vec<CompactModelMessage> {
    let mut out = Vec::new();
    for message in messages {
        match message {
            ModelMessage::System { content, .. } => out.push(text_message("system", content)),
            ModelMessage::User { content, .. } => {
                let blocks = match content {
                    Content::Text(text) => vec![text_block(text)],
                    Content::Parts(parts) => parts
                        .iter()
                        .filter_map(|part| match part {
                            UserContentPart::Text(part) => Some(text_block(&part.text)),
                            UserContentPart::Image(_) | UserContentPart::File(_) => None,
                        })
                        .collect(),
                };
                out.push(blocks_message("user", blocks, None));
            }
            ModelMessage::Assistant { content, .. } => {
                let (blocks, calls) = match content {
                    Content::Text(text) => (vec![text_block(text)], Vec::new()),
                    Content::Parts(parts) => assistant_blocks(parts),
                };
                out.push(blocks_message(
                    "assistant",
                    blocks,
                    (!calls.is_empty()).then_some(calls),
                ));
            }
            ModelMessage::Tool { content, .. } => {
                for part in content {
                    if let ToolContentPart::ToolResult(result) = part {
                        out.push(text_message("tool", &tool_output_text(&result.output)));
                    }
                }
            }
        }
    }
    out
}

fn assistant_blocks(
    parts: &[AssistantContentPart],
) -> (Vec<ModelMessageContentBlock>, Vec<CompactToolCall>) {
    let mut blocks = Vec::new();
    let mut calls = Vec::new();
    for part in parts {
        match part {
            AssistantContentPart::Text(part) => blocks.push(text_block(&part.text)),
            AssistantContentPart::Reasoning(part) => blocks.push(
                ModelMessageContentBlock::Reasoning(ModelReasoningContentBlock {
                    text: part.text.clone(),
                    provider_options: None,
                }),
            ),
            AssistantContentPart::ToolCall(call) => calls.push(CompactToolCall {
                name: call.tool_name.clone(),
                input: call.input.clone(),
            }),
            AssistantContentPart::File(_)
            | AssistantContentPart::ToolResult(_)
            | AssistantContentPart::ToolApprovalRequest(_) => {}
        }
    }
    (blocks, calls)
}

/// The text the model reads of a tool result.
fn tool_output_text(output: &ToolResultOutput) -> String {
    match output {
        ToolResultOutput::Text { value, .. } | ToolResultOutput::ErrorText { value, .. } => {
            value.clone()
        }
        ToolResultOutput::Json { value, .. } | ToolResultOutput::ErrorJson { value, .. } => {
            zc_json::stringify::to_string(value)
        }
        ToolResultOutput::ExecutionDenied { reason, .. } => reason.clone().unwrap_or_default(),
        ToolResultOutput::Content { value } => value
            .iter()
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n\n"),
    }
}

fn text_block(text: &str) -> ModelMessageContentBlock {
    ModelMessageContentBlock::Text(ModelTextContentBlock {
        text: text.to_string(),
    })
}

fn text_message(role: &str, text: &str) -> CompactModelMessage {
    CompactModelMessage {
        role: role.to_string(),
        content: ModelMessageContent::Text(text.to_string()),
        tool_calls: None,
    }
}

fn blocks_message(
    role: &str,
    blocks: Vec<ModelMessageContentBlock>,
    tool_calls: Option<Vec<CompactToolCall>>,
) -> CompactModelMessage {
    CompactModelMessage {
        role: role.to_string(),
        content: ModelMessageContent::Blocks(blocks),
        tool_calls,
    }
}

/// The token usage of the latest committed answer: where it is in the history and its counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LastAnswerUsage {
    /// The index of that assistant message in the history given to [`context_tokens`].
    pub message_index: usize,
    /// Input tokens.
    pub input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Total tokens, when the endpoint reports it.
    pub total_tokens: Option<u64>,
}

/// The count the automatic check compares, and where it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenCount {
    /// The count.
    pub tokens: u64,
    /// Provider usage or estimate.
    pub source: AutoCompactTokenSource,
}

/// `buildProviderUsageTokenOverride` (methods/compact.ts) over `persistedTokenUsageBaseline`:
/// `None` without a usable usage (no input tokens, or the answer is outside the history).
pub fn provider_usage_override(
    history: &[CompactModelMessage],
    last_answer: Option<LastAnswerUsage>,
) -> Option<AutoCompactTokenOverride> {
    let usage = last_answer?;
    if usage.message_index >= history.len() {
        return None;
    }
    let input = usage
        .total_tokens
        .filter(|_| usage.input_tokens == 0)
        .map_or(usage.input_tokens, |total| {
            total.saturating_sub(usage.output_tokens)
        });
    if input == 0 {
        return None;
    }
    // A missing output count is stored as 0; without a total it cannot prove that the usage
    // covers the answer, so the answer is then estimated as well.
    let context_usage = if usage.output_tokens > 0 {
        Some(input + usage.output_tokens)
    } else {
        usage.total_tokens.filter(|total| *total >= input)
    };
    let incremental_start = if context_usage.is_some() {
        usage.message_index + 1
    } else {
        usage.message_index
    };
    let incremental = estimate_message_tokens(&history[incremental_start..]);
    let base = context_usage.unwrap_or(input) as i64;
    Some(AutoCompactTokenOverride {
        base_token_count: Some(base),
        cache_read_tokens: Some(0),
        cache_write_tokens: Some(0),
        context_usage_token_count: context_usage.map(|tokens| tokens as i64),
        incremental_token_count: Some(incremental),
        output_tokens: Some(usage.output_tokens as i64),
        token_count: base + incremental,
    })
}

/// The count of the history: the latest answer's usage plus the estimate after it, else the
/// estimate of everything (probe B2: 970,000 + 7 + 5 = 970,012).
pub fn context_tokens(
    history: &[ModelMessage],
    last_answer: Option<LastAnswerUsage>,
) -> TokenCount {
    let messages = compact_messages(history);
    match provider_usage_override(&messages, last_answer) {
        Some(usage) => TokenCount {
            tokens: usage.token_count.max(0) as u64,
            source: AutoCompactTokenSource::ProviderUsage,
        },
        None => TokenCount {
            tokens: estimate_message_tokens(&messages).max(0) as u64,
            source: AutoCompactTokenSource::Estimate,
        },
    }
}

/// What the check before a request decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// Compact before this request.
    pub compact: bool,
    /// The original's reason.
    pub reason: AutoCompactDecisionReason,
    /// The count compared.
    pub tokens: TokenCount,
    /// The threshold.
    pub threshold: u64,
    /// The rapid-refill breaker tripped: the turn fails with [`rapid_refill_error_text`].
    pub rapid_refill_blocked: bool,
}

/// The rapid-refill tracking of one turn (`CompactLoopTracking`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CompactTracking {
    consecutive_rapid_refills: u32,
    tool_turns_since_compact: u32,
}

/// `RapidRefillDecision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RapidRefill {
    /// The rapid refills in a row this compaction would make.
    pub consecutive_rapid_refills: u32,
    /// Block the compaction and fail the turn.
    pub should_block: bool,
    /// Finished tool batches since the previous compaction.
    pub tool_turns_since_compact: u32,
}

/// The automatic compaction state of a chat session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactPolicy {
    consecutive_failures: u32,
    tracking: Option<CompactTracking>,
    reactive_attempted_in_step: bool,
}

/// The inputs of [`CompactPolicy::decide`].
#[derive(Debug, Clone, Copy)]
pub struct DecideInput<'a> {
    /// The request's history (prefix included).
    pub history: &'a [ModelMessage],
    /// The window ([`context_window`]).
    pub window: u64,
    /// `--max-tokens`.
    pub max_output: Option<u64>,
    /// The latest answer's usage in `history`.
    pub last_answer: Option<LastAnswerUsage>,
}

impl CompactPolicy {
    /// A fresh session.
    pub fn new() -> CompactPolicy {
        CompactPolicy::default()
    }

    /// A new turn: the rapid-refill tracking belongs to one turn.
    pub fn begin_turn(&mut self) {
        self.tracking = None;
        self.reactive_attempted_in_step = false;
    }

    /// The failures in a row (3 stop automatic compaction until one succeeds).
    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }

    /// `evaluateRapidRefill`.
    pub fn evaluate_rapid_refill(&self) -> RapidRefill {
        let tool_turns_since_compact = self.tracking.map_or(0, |t| t.tool_turns_since_compact);
        let consecutive_rapid_refills = match self.tracking {
            Some(tracking) if tool_turns_since_compact < RAPID_REFILL_TOOL_TURN_THRESHOLD => {
                tracking.consecutive_rapid_refills + 1
            }
            _ => 0,
        };
        RapidRefill {
            consecutive_rapid_refills,
            should_block: consecutive_rapid_refills >= MAX_CONSECUTIVE_RAPID_REFILLS,
            tool_turns_since_compact,
        }
    }

    /// The check before every model request (`shouldAutoCompact` with the provider usage, then
    /// the rapid-refill breaker).
    pub fn decide(&self, input: DecideInput<'_>) -> Decision {
        let messages = compact_messages(input.history);
        let config = policy_config(input.window, input.max_output);
        let token_override = provider_usage_override(&messages, input.last_answer);
        let decision = should_auto_compact(
            &messages,
            Some(&config),
            Some(i64::from(self.consecutive_failures)),
            token_override.as_ref(),
        );
        let threshold = auto_threshold(Some(input.window), input.max_output);
        let tokens = TokenCount {
            tokens: decision.token_count.max(0) as u64,
            source: decision.token_source,
        };
        // D6.1: the floored threshold replaces the original's below half the window.
        let (compact, reason) = match decision.reason {
            AutoCompactDecisionReason::AboveThreshold
            | AutoCompactDecisionReason::BelowThreshold => {
                if tokens.tokens >= threshold {
                    (true, AutoCompactDecisionReason::AboveThreshold)
                } else {
                    (false, AutoCompactDecisionReason::BelowThreshold)
                }
            }
            other => (false, other),
        };
        Decision {
            compact,
            reason,
            tokens,
            threshold,
            rapid_refill_blocked: compact && self.evaluate_rapid_refill().should_block,
        }
    }

    /// An automatic or reactive compaction succeeded (`recordCompactSuccess` and the failure
    /// count reset).
    pub fn record_success(&mut self) {
        let rapid = self.evaluate_rapid_refill();
        self.consecutive_failures = 0;
        self.tracking = Some(CompactTracking {
            consecutive_rapid_refills: rapid.consecutive_rapid_refills,
            tool_turns_since_compact: 0,
        });
    }

    /// An automatic or reactive compaction failed (not cancelled).
    pub fn record_failure(&mut self) {
        self.consecutive_failures += 1;
    }

    /// A tool batch finished (`recordCompletedToolBatch`): a later overflow may compact again.
    pub fn tool_batch_done(&mut self) {
        self.reactive_attempted_in_step = false;
        if let Some(tracking) = self.tracking.as_mut() {
            tracking.tool_turns_since_compact += 1;
        }
    }

    /// Whether this model step may still compact after an overflow (once per step); marks it.
    pub fn take_reactive_attempt(&mut self) -> bool {
        !std::mem::replace(&mut self.reactive_attempted_in_step, true)
    }
}

/// The error text of a tripped rapid-refill breaker (`createCompactRapidRefillError`).
pub fn rapid_refill_error_text() -> String {
    format!(
        "Autocompact stopped because the context refilled within fewer than \
         {RAPID_REFILL_TOOL_TURN_THRESHOLD} tool turns after compaction \
         {MAX_CONSECUTIVE_RAPID_REFILLS} times in a row. A file or tool output may be too \
         large. Read it in smaller chunks, or start a new session."
    )
}

/// The endpoint's error as compaction reads it: its message. The SDK's error message is the
/// one of the error body (llama.cpp: "request (N tokens) exceeds the available context size (M
/// tokens), try increasing it"); the original reads no response body (`responseBody` is none of
/// the keys it walks), so neither does this.
pub fn request_error(message: &str) -> CompactRequestError {
    CompactRequestError::plain(message)
}

/// `isModelContextExceededError` on the endpoint's error message: llama.cpp's "exceeds the
/// available context size" is one (the message holds "context" and "exceed"), a bare "Bad
/// Request" is not, whatever its body says (probe `P.overflow.badRequestOnly`).
pub fn is_context_overflow(message: &str) -> bool {
    is_model_context_exceeded_error(&request_error(message))
}

/// The separator row of a compaction (`CompactTimelineRow`): the label, " | Ctrl-R to retry
/// <command>" when failed or interrupted, between two runs of dashes of
/// max(4, floor((width - center - 6) / 2)).
pub fn separator_row(
    status: CompactTimelineStatus,
    attempt: Option<i64>,
    max_attempts: Option<i64>,
    command: Option<&str>,
    width: usize,
) -> String {
    let label = match status {
        CompactTimelineStatus::Started => "Compressing context".to_string(),
        CompactTimelineStatus::Retrying => {
            let (attempt, max_attempts) = (attempt.unwrap_or(0), max_attempts.unwrap_or(0));
            if max_attempts > 0 {
                format!("Retrying context compression ({attempt}/{max_attempts})")
            } else {
                "Retrying context compression".to_string()
            }
        }
        CompactTimelineStatus::Skipped => {
            "Context is up to date; no compression needed".to_string()
        }
        CompactTimelineStatus::Failed => "Context compression failed".to_string(),
        CompactTimelineStatus::Interrupted => "Context compression interrupted".to_string(),
        CompactTimelineStatus::Completed => "Context compressed".to_string(),
    };
    let retry = matches!(
        status,
        CompactTimelineStatus::Failed | CompactTimelineStatus::Interrupted
    )
    .then(|| format!("Ctrl-R to retry {}", command.unwrap_or("/compact")));
    let center = match retry {
        Some(retry) => format!(" {label} | {retry} "),
        None => format!(" {label} "),
    };
    let center_len = zc_json::utf16::len(&center) as i64;
    let side_width = ((width as i64 - center_len - 6).div_euclid(2)).max(4) as usize;
    let line = "-".repeat(side_width);
    format!("{line}{center}{line}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_aisdk::types::{TextPart, ToolCallPart, ToolResultPart};

    fn user(text: &str) -> ModelMessage {
        ModelMessage::User {
            content: Content::Text(text.to_string()),
            provider_options: None,
        }
    }

    fn assistant(text: &str) -> ModelMessage {
        ModelMessage::Assistant {
            content: Content::Text(text.to_string()),
            provider_options: None,
        }
    }

    /// The probe's `P.parse.*` (core after TUI).
    #[test]
    fn commands_equal_the_probe() {
        let cases = [
            ("/compact", Some(None)),
            (
                "  /compact   focus on files  ",
                Some(Some("focus on files")),
            ),
            ("/compact\tfoo", Some(Some("foo"))),
            ("/compactx", None),
            ("/COMPACT", Some(None)),
            ("/compress keep it short", Some(Some("keep it short"))),
            ("/compact    ", Some(None)),
            ("compact", None),
        ];
        for (line, expected) in cases {
            let expected = expected.map(|instructions| instructions.map(str::to_string));
            assert_eq!(parse_compact_command(line), expected, "{line:?}");
        }
    }

    /// The probe's `P.threshold.*` with D6.1's floor at half the window.
    #[test]
    fn thresholds_and_windows() {
        assert_eq!(auto_threshold(Some(204_800), None), 170_800);
        assert_eq!(auto_threshold(Some(204_800), Some(4096)), 187_704);
        assert_eq!(auto_threshold(None, None), 166_000);
        assert_eq!(auto_threshold(Some(1_000_000), Some(1_000_000)), 966_000);
        assert_eq!(auto_threshold(Some(8192), None), 4096);
        assert_eq!(auto_threshold(Some(40_000), None), 20_000);
        assert_eq!(context_window(Some(65_536), Some(204_800)), 65_536);
        assert_eq!(context_window(None, Some(204_800)), 204_800);
        assert_eq!(context_window(None, None), 200_000);
        assert_eq!(parse_context_window_option(" 8192 "), Ok(8192));
        assert!(parse_context_window_option("0").is_err());
        assert!(parse_context_window_option("+5").is_err());
        assert!(parse_context_window_option("8k").is_err());
    }

    fn history(usage_answer: &str) -> Vec<ModelMessage> {
        vec![
            ModelMessage::System {
                content: "s".to_string(),
                provider_options: None,
            },
            user("first"),
            assistant(usage_answer),
            user("x".repeat(15).as_str()),
        ]
    }

    /// Probe B2's measure: usage input 970,000 + output 7, plus the estimate after the answer.
    #[test]
    fn tokens_come_from_the_latest_usage() {
        let history = history("Read done.");
        let usage = LastAnswerUsage {
            message_index: 2,
            input_tokens: 970_000,
            output_tokens: 7,
            total_tokens: Some(970_007),
        };
        let count = context_tokens(&history, Some(usage));
        assert_eq!(
            (count.tokens, count.source),
            (970_012, AutoCompactTokenSource::ProviderUsage)
        );
        let no_output = LastAnswerUsage {
            output_tokens: 0,
            total_tokens: None,
            ..usage
        };
        assert_eq!(
            context_tokens(&history, Some(no_output)).tokens,
            970_000 + 4 + 5
        );
        let estimate = context_tokens(&history, None);
        assert_eq!(
            (estimate.tokens, estimate.source),
            (1 + 2 + 4 + 5, AutoCompactTokenSource::Estimate)
        );
        let outside = LastAnswerUsage {
            message_index: 9,
            ..usage
        };
        assert_eq!(
            context_tokens(&history, Some(outside)).source,
            AutoCompactTokenSource::Estimate
        );
    }

    #[test]
    fn tool_calls_and_results_are_measured() {
        let messages = vec![
            ModelMessage::Assistant {
                content: Content::Parts(vec![
                    AssistantContentPart::Text(TextPart {
                        text: "y".repeat(31),
                        provider_options: None,
                    }),
                    AssistantContentPart::ToolCall(ToolCallPart {
                        tool_call_id: "call_1".to_string(),
                        tool_name: "Read".to_string(),
                        input: serde_json::json!({ "file_path": "/a" }),
                        provider_executed: None,
                        provider_options: None,
                    }),
                ]),
                provider_options: None,
            },
            ModelMessage::Tool {
                content: vec![ToolContentPart::ToolResult(Box::new(ToolResultPart {
                    tool_call_id: "call_1".to_string(),
                    tool_name: "Read".to_string(),
                    output: ToolResultOutput::Text {
                        value: "zzz".to_string(),
                        provider_options: None,
                    },
                    provider_options: None,
                }))],
                provider_options: None,
            },
        ];
        // The probe's P.estimate without its user message: 29 - 10.
        assert_eq!(context_tokens(&messages, None).tokens, 19);
    }

    /// `P.decide.*` and the breakers.
    #[test]
    fn the_policy_decides_as_the_original() {
        let history = history("Read done.");
        let usage = |tokens: u64| LastAnswerUsage {
            message_index: 2,
            input_tokens: tokens,
            output_tokens: 1,
            total_tokens: None,
        };
        let input = |tokens: u64| DecideInput {
            history: &history,
            window: 204_800,
            max_output: None,
            last_answer: Some(usage(tokens)),
        };
        let mut policy = CompactPolicy::new();
        let below = policy.decide(input(170_799 - 1 - 5));
        assert_eq!(
            (below.compact, below.reason, below.threshold),
            (false, AutoCompactDecisionReason::BelowThreshold, 170_800)
        );
        let at = policy.decide(input(170_800 - 1 - 5));
        assert_eq!((at.compact, at.tokens.tokens), (true, 170_800));
        for _ in 0..3 {
            policy.record_failure();
        }
        assert_eq!(
            policy.decide(input(999_999)).reason,
            AutoCompactDecisionReason::CircuitBreaker
        );
        policy.record_success();
        assert_eq!(policy.consecutive_failures(), 0);
        let fresh = DecideInput {
            history: &history[..2],
            ..input(999_999)
        };
        assert_eq!(
            policy.decide(fresh).reason,
            AutoCompactDecisionReason::NotEnoughMessages
        );

        // Rapid refill: the third compaction in a row with fewer than 3 tool batches between.
        let mut policy = CompactPolicy::new();
        policy.begin_turn();
        policy.record_success();
        policy.tool_batch_done();
        policy.record_success();
        assert!(!policy.decide(input(999_999)).rapid_refill_blocked);
        policy.record_success();
        let blocked = policy.decide(input(999_999));
        assert!(blocked.compact && blocked.rapid_refill_blocked);
        policy.begin_turn();
        assert!(!policy.decide(input(999_999)).rapid_refill_blocked);
        assert!(rapid_refill_error_text().starts_with(
            "Autocompact stopped because the context refilled within fewer than 3 tool turns after compaction 3 times in a row."
        ));
        assert!(policy.take_reactive_attempt());
        assert!(!policy.take_reactive_attempt());
        policy.tool_batch_done();
        assert!(policy.take_reactive_attempt());
    }

    /// The probe's `P.overflow` on the endpoint's error.
    #[test]
    fn overflow_equals_the_probe() {
        let llama = "request (210000 tokens) exceeds the available context size (204800 tokens), try increasing it";
        assert!(is_context_overflow(llama));
        assert!(!is_context_overflow("Bad Request"));
        assert!(is_context_overflow("Prompt is too long"));
        assert!(request_error(llama).cause.texts.len() == 1);
    }

    #[test]
    fn separator_rows() {
        let row = separator_row(CompactTimelineStatus::Completed, None, None, None, 80);
        assert_eq!(row, format!("{0} Context compressed {0}", "-".repeat(27)));
        let failed = separator_row(CompactTimelineStatus::Failed, Some(1), None, None, 80);
        assert_eq!(
            failed,
            format!(
                "{0} Context compression failed | Ctrl-R to retry /compact {0}",
                "-".repeat(9)
            )
        );
        let retrying = separator_row(CompactTimelineStatus::Retrying, Some(2), Some(3), None, 20);
        assert_eq!(retrying, "---- Retrying context compression (2/3) ----");
        let interrupted = separator_row(
            CompactTimelineStatus::Interrupted,
            None,
            None,
            Some("/compact x"),
            100,
        );
        assert!(
            interrupted.contains(" Context compression interrupted | Ctrl-R to retry /compact x ")
        );
        assert_eq!(COMPACTING_STATUS, "Compressing context...");
    }
}
