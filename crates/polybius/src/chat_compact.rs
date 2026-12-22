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
//! - [`AutoCompact`], [`auto_compact_threshold`], [`CompactPolicy::decide_with_setting`],
//!   [`context_full_text`]: DEVIATION ordered by the user (coordinator 2026-12-01 13:55, R27):
//!   automatic compaction at 95 percent of the window (or 75, 80, 90 percent, or off), and a
//!   guard that stops a request once the context is full (window minus 1,000 tokens) while no
//!   automatic compaction may run. It replaces the original's formula and D6.1; the old
//!   [`auto_threshold`] and [`CompactPolicy::decide`] stay until the screen has moved over.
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
//! - [`compact`]: one compaction (`compactActiveConversation` over [`CompactActiveHost`]) with
//!   the screen's history ([`ScreenEntry`]), the rows through `chat_store::TurnRecorder`
//!   (`compact_timeline`, `compact_model_usage`, `compact_summary`), the summary request
//!   through a [`CompactSummaryModel`] the caller passes ([`EndpointSummaryModel`] at the
//!   endpoint; tests a stand-in), its stream folded by [`SummaryStreamFold`].
//!
//! Differences (lanes/t2/STATUS.md "Brief 11"): the new history is summary, kept round,
//! reminders (`buildPostCompactRuntimeEntries`); the original's request projection then moves
//! the agent listing in front of a kept trailing prompt (probe B2), the screen sends them in
//! the entries' order. A failed save of the summary stops saving (shown once) and the
//! compaction stands; the original removes the rows it wrote and fails the compaction.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use serde_json::{Value, json};
use zc_aisdk::compat_provider::{OpenAICompatibleProviderSettings, create_openai_compatible};
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{NetFetch, SharedFetch};
use zc_aisdk::generate_text::{GenerateTextOptions, generate_text};
use zc_aisdk::prompt::CallSettings;
use zc_aisdk::prompt::{
    AssistantContentPart, Content, ModelMessage, ToolContentPart, UserContentPart,
};
use zc_aisdk::stream_text::{StreamTextOptions, TextStreamPart, stream_text};
use zc_aisdk::tools::ToolSet;
use zc_aisdk::types::{LanguageModel, ToolResultOutput};
use zc_aisdk::usage::LanguageModelUsage;
use zc_contracts::compact::index::{
    CompactBoundaryPayload, CompactPhase, CompactTimelinePayload, CompactTimelineStatus,
    CompactTrigger,
};
use zc_contracts::interfaces::shared::{create_message_id, create_part_id};
use zc_contracts::tracing::tracer::TraceContext;
use zc_core::agent::agent_listing_metadata::AgentListingDelta;
use zc_core::compact::manual::TokenUsageLike;
use zc_core::runtime::helpers::compact::{CompactFailureError, CompactPostEntry};
use zc_core::runtime::helpers::compact_post_reminders::{
    PostCompactReadStateInput, build_post_compact_read_state_reminder_entries,
};
use zc_core::runtime::helpers::compact_preservation::{
    PersistedCompactTail, count_compact_preserved_runtime_messages, select_persisted_compact_tail,
};
use zc_core::runtime::helpers::compact_selection::CompactRuntimeEntry;
use zc_core::runtime::methods::compact_active::{
    CompactActiveError, CompactActiveHost, CompactActiveInput, CompactAttemptOutcome,
    CompactSummaryRecord, compact_active_conversation,
};
use zc_core::runtime::methods::compact_summary_model_request::{
    CompactStreamFailure, CompactSummaryModel, CompactSummaryModelRequest, CompactSummaryResult,
};
use zc_core::tool::types::ReadFileStateMap;
use zc_net::client::Client;
use zc_rt::CancelToken;

use crate::chat_agent::{merge_leading_system_messages, normalize_reasoning_history};
use crate::chat_client::{Endpoint, Sampling, StallWatch};
use crate::chat_session::PROVIDER_ID;
use crate::chat_store::{
    CompactReminderRow, CompactSummaryRows, CompactUsageEnd, SessionFacts, StepUsage, TurnRecorder,
};
use zc_contracts::model::index::{
    ModelMessageContent, ModelMessageContentBlock, ModelReasoningContentBlock,
    ModelTextContentBlock,
};
use zc_core::compact::manual::{CompactModelMessage, CompactToolCall, estimate_message_tokens};
use zc_core::compact::policy::{
    AutoCompactDecisionReason, AutoCompactPolicyConfig, AutoCompactTokenOverride,
    AutoCompactTokenSource, DEFAULT_COMPACT_CONTEXT_WINDOW, MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES,
    get_auto_compact_threshold, should_auto_compact,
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactPolicy {
    consecutive_failures: u32,
    tracking: Option<CompactTracking>,
    reactive_attempted_in_step: bool,
    auto: AutoCompact,
}

impl Default for CompactPolicy {
    fn default() -> Self {
        CompactPolicy {
            consecutive_failures: 0,
            tracking: None,
            reactive_attempted_in_step: false,
            auto: AUTO_COMPACT_DEFAULT,
        }
    }
}

/// The user's automatic compaction setting (R27): off, or a percentage of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoCompact {
    /// No automatic and no reactive compaction; the guard stops a full context.
    Off,
    /// Compact once the context reaches this percentage of the window (75, 80, 90 or 95).
    Percent(u8),
}

/// The setting a session starts with.
pub const AUTO_COMPACT_DEFAULT: AutoCompact = AutoCompact::Percent(95);

/// The percentages [`parse_auto_compact`] accepts.
const AUTO_COMPACT_PERCENTS: [u8; 4] = [75, 80, 90, 95];

/// The tokens the guard keeps free: the context is full at the window minus this.
pub const CONTEXT_FULL_RESERVE: u64 = 1_000;

/// `75`, `80`, `90`, `95` (a trailing `%` allowed) or `off`, in any letter case, surrounding
/// blanks ignored.
pub fn parse_auto_compact(text: &str) -> Result<AutoCompact, String> {
    let trimmed = js_trim(text);
    if trimmed.eq_ignore_ascii_case("off") {
        return Ok(AutoCompact::Off);
    }
    let digits = trimmed.strip_suffix('%').unwrap_or(trimmed);
    AUTO_COMPACT_PERCENTS
        .iter()
        .find(|percent| percent.to_string() == digits)
        .map(|percent| AutoCompact::Percent(*percent))
        .ok_or_else(|| {
            format!(
                "Automatic compaction takes 75, 80, 90, 95 (percent of the context window) or \
                 off, not \"{trimmed}\""
            )
        })
}

/// `95%` or `off`.
pub fn auto_compact_label(setting: AutoCompact) -> String {
    match setting {
        AutoCompact::Off => "off".to_string(),
        AutoCompact::Percent(percent) => format!("{percent}%"),
    }
}

/// The automatic threshold of `window` under `setting`: `window * percent / 100` whole tokens,
/// none when off.
pub fn auto_compact_threshold(window: u64, setting: AutoCompact) -> Option<u64> {
    match setting {
        AutoCompact::Off => None,
        AutoCompact::Percent(percent) => Some(window * u64::from(percent) / 100),
    }
}

/// The count at which the context is full: the window minus [`CONTEXT_FULL_RESERVE`], at
/// least 1.
pub fn context_full_limit(window: u64) -> u64 {
    window.saturating_sub(CONTEXT_FULL_RESERVE).max(1)
}

/// What [`CompactPolicy::decide_with_setting`] decided before a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextDecision {
    /// Send the request.
    Fine,
    /// Compact automatically before the request (the caller still checks
    /// [`CompactPolicy::evaluate_rapid_refill`], as with [`Decision::rapid_refill_blocked`]).
    CompactDue {
        /// The measured tokens.
        tokens: u64,
        /// The threshold they reached.
        threshold: u64,
    },
    /// The context is full and no automatic compaction may run: stop the request and show
    /// [`context_full_text`].
    ContextFull {
        /// The measured tokens.
        tokens: u64,
        /// The window.
        window: u64,
    },
}

/// The line the screen shows when the guard stops a request.
pub fn context_full_text(tokens: u64, window: u64, setting: AutoCompact) -> String {
    let counts = format!("{} of {} tokens", thousands(tokens), thousands(window));
    match setting {
        AutoCompact::Off => format!(
            "Context is full ({counts}). Automatic compaction is off. Type /compact to \
             summarize the conversation, or /autocompact 95 to turn it on."
        ),
        AutoCompact::Percent(_) => format!(
            "Context is full ({counts}) and automatic compaction failed \
             {MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES} times. Type /compact to try again."
        ),
    }
}

/// `198900` as `198,900`.
fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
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

    /// Changes the automatic compaction setting (R27).
    pub fn set_auto_compact(&mut self, setting: AutoCompact) {
        self.auto = setting;
    }

    /// The automatic compaction setting.
    pub fn auto_compact(&self) -> AutoCompact {
        self.auto
    }

    /// Whether a server overflow may compact and resend (R27): not when automatic compaction
    /// is off. The once-per-step rule stays with [`CompactPolicy::take_reactive_attempt`].
    pub fn reactive_allowed(&self) -> bool {
        matches!(self.auto, AutoCompact::Percent(_))
    }

    /// The check before every model request under the user's setting (R27), counting tokens
    /// as [`CompactPolicy::decide`] does. With a percentage: [`ContextDecision::CompactDue`]
    /// once the tokens reach the threshold, unless the circuit breaker is open (3 failures in
    /// a row) or the history is too short to compact; the threshold is never above the full
    /// limit, so that a small window compacts before it is full (8,192 at 95%: 7,782 is above
    /// the limit 7,192, so 7,192). [`ContextDecision::ContextFull`] once the tokens reach
    /// [`context_full_limit`] while the setting is off or the breaker is open. A manual
    /// `/compact` does not ask this.
    pub fn decide_with_setting(&self, input: DecideInput<'_>) -> ContextDecision {
        let messages = compact_messages(input.history);
        let config = policy_config(input.window, input.max_output);
        let token_override = provider_usage_override(&messages, input.last_answer);
        let decision = should_auto_compact(
            &messages,
            Some(&config),
            Some(i64::from(self.consecutive_failures)),
            token_override.as_ref(),
        );
        let tokens = decision.token_count.max(0) as u64;
        let full = context_full_limit(input.window);
        let blocked = match (self.auto, decision.reason) {
            (AutoCompact::Off, _) | (_, AutoCompactDecisionReason::CircuitBreaker) => true,
            (AutoCompact::Percent(_), AutoCompactDecisionReason::NotEnoughMessages) => {
                return ContextDecision::Fine;
            }
            _ => false,
        };
        if blocked {
            return if tokens >= full {
                ContextDecision::ContextFull {
                    tokens,
                    window: input.window,
                }
            } else {
                ContextDecision::Fine
            };
        }
        match auto_compact_threshold(input.window, self.auto) {
            Some(threshold) if tokens >= threshold.min(full) => ContextDecision::CompactDue {
                tokens,
                threshold: threshold.min(full),
            },
            _ => ContextDecision::Fine,
        }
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

// ---------------------------------------------------------------------------------------------
// The compaction itself (lanes/t2/BRIEF-11; R23b part B)
// ---------------------------------------------------------------------------------------------

/// The source of the agent-type listing reminder.
pub const AGENT_LISTING_REMINDER_SOURCE: &str = "agent_listing_delta";
/// The source of the approved plan file's reminder (`plan_file_reference`).
pub const PLAN_FILE_REMINDER_SOURCE: &str = "plan_file_reference";

/// A system reminder of the screen's history: its source, the runtime metadata its saved row
/// carries, and its body (without the tags).
#[derive(Debug, Clone, PartialEq)]
pub struct ReminderAttachment {
    /// The source.
    pub source: String,
    /// `{ source, agentListingDelta? }`.
    pub runtime_message: Value,
    /// The body.
    pub body: String,
}

/// One message of the screen's history as compaction sees it (`RuntimeMessageEntry`).
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenEntry {
    /// The provider message.
    pub message: ModelMessage,
    /// Part of the context prefix (system prompt, instructions, skills listing).
    pub prefix: bool,
    /// A system reminder attachment (the post-compaction reminders).
    pub reminder: Option<ReminderAttachment>,
}

impl ScreenEntry {
    fn plain(message: ModelMessage) -> ScreenEntry {
        ScreenEntry {
            message,
            prefix: false,
            reminder: None,
        }
    }

    fn reminder(source: &str, runtime_message: Value, body: String) -> ScreenEntry {
        ScreenEntry {
            message: user_message(&format!("<system-reminder>\n{body}\n</system-reminder>")),
            prefix: false,
            reminder: Some(ReminderAttachment {
                source: source.to_string(),
                runtime_message,
                body,
            }),
        }
    }
}

impl CompactRuntimeEntry for ScreenEntry {
    fn compact_role(&self) -> &str {
        match self.message {
            ModelMessage::System { .. } => "system",
            ModelMessage::User { .. } => "user",
            ModelMessage::Assistant { .. } => "assistant",
            ModelMessage::Tool { .. } => "tool",
        }
    }

    fn is_context_prefix(&self) -> bool {
        self.prefix
    }

    fn is_attachment(&self) -> bool {
        self.reminder.is_some()
    }

    fn provider_messages(&self) -> Vec<CompactModelMessage> {
        compact_messages(std::slice::from_ref(&self.message))
    }

    fn plain_user(content: &str) -> ScreenEntry {
        ScreenEntry::plain(user_message(content))
    }

    fn attachment_source(&self) -> Option<&str> {
        self.reminder
            .as_ref()
            .map(|reminder| reminder.source.as_str())
    }
}

impl CompactPostEntry for ScreenEntry {
    /// The screen's provider messages carry no token usage: nothing to invalidate.
    fn invalidated(&self) -> ScreenEntry {
        self.clone()
    }
}

fn user_message(text: &str) -> ModelMessage {
    ModelMessage::User {
        content: Content::Text(text.to_string()),
        provider_options: None,
    }
}

/// The reminders that follow a summary (`compact-active.ts`: the agent listing, the approved
/// plan file, the files read recently, in that order). The caller has them: the screen's
/// session owns the listing, the plan and the read-file state.
#[derive(Debug, Clone, Copy, Default)]
pub struct CompactReminders<'a> {
    /// The whole agent-type listing again (`collectRuntimeAgentListing` after the history was
    /// replaced: an `isInitial` delta) and its body; `None` without the Agent tool.
    pub agent_listing: Option<(&'a AgentListingDelta, &'a str)>,
    /// The body of the approved plan file's reminder (`readApprovedPlanFileReferenceEntry`).
    pub plan_file: Option<&'a str>,
    /// The read-file state before the compaction (`buildPostCompactReadStateReminderEntries`).
    pub read_file_state: Option<&'a ReadFileStateMap>,
}

/// One compaction the screen asks for.
#[derive(Debug, Clone, Copy)]
pub struct CompactJob<'a> {
    /// `/compact` (manual), the check before a request (auto), the endpoint's overflow
    /// (reactive).
    pub trigger: CompactTrigger,
    /// `mid_turn` for an automatic check after the turn's first request; `None` = by trigger
    /// (manual `standalone_turn`, auto `pre_request`, reactive `reactive`).
    pub phase: Option<CompactPhase>,
    /// `/compact <instructions>`.
    pub instructions: Option<&'a str>,
    /// The messages of the request: the context prefix, then the history.
    pub messages: &'a [ModelMessage],
    /// How many leading messages of `messages` are the context prefix.
    pub prefix_len: usize,
    /// The automatic threshold ([`auto_threshold`]), for the boundary's
    /// `willRetriggerNextTurn`.
    pub threshold: Option<u64>,
    /// The model's output limit (`optionSpecs.maxOutputTokens.max` of the original): the user's
    /// `--max-tokens`, else a configured model's declared maximum (`Endpoint::max_output_tokens`);
    /// the summary asks for at most min(20,000, it) (`capCompactSummaryMaxOutputTokens`).
    pub max_output: Option<u64>,
    /// A reactive compaction: the endpoint's error message.
    pub overflow: Option<&'a str>,
    /// The reminders after the summary.
    pub reminders: CompactReminders<'a>,
}

/// A compaction that ran or had nothing to do.
#[derive(Debug, Clone, PartialEq)]
pub struct Compacted {
    /// "Compacted" or "Context is up to date; no compression needed" (the command's answer).
    pub display_text: &'static str,
    /// Nothing was compacted (the history is unchanged).
    pub skipped: bool,
    /// The history to continue with, WITHOUT the context prefix: the summary message, the kept
    /// round, the reminders (`buildPostCompactRuntimeEntries`).
    pub history: Vec<ModelMessage>,
    /// The boundary of a compaction that ran.
    pub boundary: Option<CompactBoundaryPayload>,
    /// The estimate of the history after it (the context meter until the next answer).
    pub true_post_compact_tokens: Option<i64>,
    /// The notice of a failed save (saving stopped), to show once.
    pub notice: Option<String>,
}

/// Why a compaction did not finish, and the notice of a failed save.
#[derive(Debug, Clone)]
pub struct CompactFailure {
    /// Cancelled (Escape) or failed, with the reason.
    pub error: CompactActiveError,
    /// The notice of a failed save, to show once.
    pub notice: Option<String>,
}

/// Where a compaction writes: the turn's recorder and the session's facts (`None`: the
/// screen does not save).
pub struct CompactRows<'a> {
    /// The turn's recorder.
    pub recorder: &'a mut TurnRecorder,
    /// The session's facts.
    pub facts: &'a SessionFacts,
}

struct ScreenHost<'a, 'm> {
    model: &'m mut dyn CompactSummaryModel<ModelMessage>,
    rows: Option<CompactRows<'a>>,
    progress: &'m mut dyn FnMut(&CompactTimelinePayload),
    reminders: CompactReminders<'a>,
    max_output: Option<u64>,
    latest: Option<String>,
    request_started: i64,
    notice: Option<String>,
}

impl ScreenHost<'_, '_> {
    fn keep_notice(&mut self, result: Result<(), String>) {
        if let Err(notice) = result {
            self.notice.get_or_insert(notice);
        }
    }
}

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

impl CompactActiveHost<ScreenEntry> for ScreenHost<'_, '_> {
    type Message = ModelMessage;

    fn request_messages(&self, entries: &[ScreenEntry], compact_prompt: &str) -> Vec<ModelMessage> {
        let mut messages: Vec<ModelMessage> =
            entries.iter().map(|entry| entry.message.clone()).collect();
        messages.push(user_message(compact_prompt));
        messages
    }

    fn summary_model(&mut self) -> &mut dyn CompactSummaryModel<ModelMessage> {
        self.request_started = wall_ms();
        &mut *self.model
    }

    fn model_max_output_tokens(&self) -> Option<i64> {
        self.max_output
            .and_then(|tokens| i64::try_from(tokens).ok())
    }

    fn persist_timeline(&mut self, payload: &CompactTimelinePayload) {
        if let Some(rows) = self.rows.as_mut() {
            let result = rows.recorder.compact_timeline(rows.facts, payload);
            self.keep_notice(result);
        }
        (self.progress)(payload);
    }

    fn record_model_usage(&mut self, outcome: Result<&CompactSummaryResult, &CompactRequestError>) {
        let Some(rows) = self.rows.as_mut() else {
            return;
        };
        let usage = outcome.ok().map(|result| StepUsage {
            input: result.usage.input_tokens.unwrap_or(0),
            output: result.usage.output_tokens.unwrap_or(0),
            total: result.usage.total_tokens,
            reasoning: result.usage.reasoning_tokens.unwrap_or(0),
            cache_read: result.usage.cache_read_tokens.unwrap_or(0),
            cache_write: result.usage.cache_write_tokens.unwrap_or(0),
        });
        let end = match (outcome, &usage) {
            (Ok(result), Some(usage)) => CompactUsageEnd::Answered {
                finish_reason: &result.finish_reason,
                tool_calls: result.tool_call_names.len(),
                usage,
            },
            (Err(error), _) => CompactUsageEnd::Failed {
                message: &error.message,
                cancelled: error.cancelled,
                context_exceeded: is_model_context_exceeded_error(error),
            },
            (Ok(_), None) => return,
        };
        rows.recorder
            .compact_model_usage(rows.facts, self.request_started, end);
    }

    fn post_compact_reminders(&mut self, preserved: &[ScreenEntry]) -> Vec<ScreenEntry> {
        let mut out = Vec::new();
        if let Some((delta, body)) = self.reminders.agent_listing {
            let delta = serde_json::to_value(delta).unwrap_or(Value::Null);
            out.push(ScreenEntry::reminder(
                AGENT_LISTING_REMINDER_SOURCE,
                json!({ "source": AGENT_LISTING_REMINDER_SOURCE, "agentListingDelta": delta }),
                body.to_string(),
            ));
        }
        if let Some(body) = self.reminders.plan_file {
            out.push(ScreenEntry::reminder(
                PLAN_FILE_REMINDER_SOURCE,
                json!({ "source": PLAN_FILE_REMINDER_SOURCE }),
                body.to_string(),
            ));
        }
        let preserved_messages: Vec<CompactModelMessage> = preserved
            .iter()
            .flat_map(CompactRuntimeEntry::provider_messages)
            .collect();
        for reminder in build_post_compact_read_state_reminder_entries(PostCompactReadStateInput {
            preserved_messages: &preserved_messages,
            read_file_state: self.reminders.read_file_state,
            ..PostCompactReadStateInput::default()
        }) {
            out.push(ScreenEntry::reminder(
                &reminder.source,
                json!({ "source": reminder.source }),
                reminder.content,
            ));
        }
        out
    }

    fn summary_entry(&self, content: &str) -> ScreenEntry {
        ScreenEntry::plain(user_message(content))
    }

    fn persisted_tail(
        &mut self,
        summary_message_id: &str,
        groups_preserved: usize,
        preserved_entries: &[ScreenEntry],
    ) -> PersistedCompactTail {
        match self.rows.as_ref() {
            Some(rows) => select_persisted_compact_tail(
                &rows.recorder.compact_preservable_messages(),
                summary_message_id,
                groups_preserved,
            ),
            None => PersistedCompactTail {
                preserved_segment: None,
                kept_message_count: count_compact_preserved_runtime_messages(preserved_entries)
                    as i64,
            },
        }
    }

    fn persist_summary(
        &mut self,
        record: &CompactSummaryRecord<'_, ScreenEntry>,
    ) -> Result<(), CompactFailureError> {
        let Some(rows) = self.rows.as_mut() else {
            return Ok(());
        };
        let reminders: Vec<CompactReminderRow> = record
            .post_compact_reminder_entries
            .iter()
            .filter_map(|entry| entry.reminder.as_ref())
            .map(|reminder| CompactReminderRow {
                runtime_message: reminder.runtime_message.clone(),
                content: reminder.body.clone(),
            })
            .collect();
        let result = rows.recorder.compact_summary(
            rows.facts,
            &CompactSummaryRows {
                summary_message_id: record.summary_message_id,
                content: record.content,
                summary: record.summary,
                boundary: record.boundary,
                operation_id: record.operation_id,
                reminders: &reminders,
            },
        );
        // A failed save stops saving and is shown once; the compaction itself stands (the
        // screen's history is not the store's).
        self.keep_notice(result);
        Ok(())
    }

    fn latest_conversation_message_id(&self) -> Option<String> {
        match self.rows.as_ref() {
            Some(rows) => rows.recorder.latest_message_id(),
            None => self.latest.clone(),
        }
    }

    fn set_latest_conversation_message_id(&mut self, id: &str) {
        match self.rows.as_mut() {
            Some(rows) => rows.recorder.set_latest_message_id(id),
            None => self.latest = Some(id.to_string()),
        }
    }

    fn new_operation_id(&mut self) -> String {
        format!("cmp_{}", zc_libs::ids::uuid_v4())
    }

    fn new_message_id(&mut self) -> String {
        create_message_id(None)
    }

    fn new_part_id(&mut self) -> String {
        create_part_id(None)
    }

    fn new_boundary_id(&mut self) -> String {
        format!("compact_{}", zc_libs::ids::uuid_v4())
    }

    fn now_ms(&self) -> i64 {
        wall_ms()
    }
}

/// One compaction (`compactActiveConversation` on the screen): selects the rounds (manual:
/// all; automatic and reactive: the last one stays), writes the timeline row through `rows`
/// and reports every status to `progress` (started, retrying n/3, completed, skipped, failed,
/// interrupted: the separator row), sends the summary request through `model` (streamed, one
/// non-streamed retry; the request is the history's messages and the compaction prompt; the
/// model's port adds the turn's tools), retries a too-long request with fewer rounds, checks
/// the answer (no tool call, a summary), saves the summary with its reminders and gives the
/// new history. An automatic compaction tries 3 times. Errors: `Cancelled` (Escape: the row
/// reads interrupted) or `Failed` (the row reads failed with the reason; a manual command then
/// answers "Compact failed", an automatic one lets the turn go on with the old history).
pub fn compact(
    job: CompactJob<'_>,
    model: &mut dyn CompactSummaryModel<ModelMessage>,
    rows: Option<CompactRows<'_>>,
    progress: &mut dyn FnMut(&CompactTimelinePayload),
    cancel: &CancelToken,
) -> Result<Compacted, CompactFailure> {
    let entries: Vec<ScreenEntry> = job
        .messages
        .iter()
        .enumerate()
        .map(|(index, message)| ScreenEntry {
            message: message.clone(),
            prefix: index < job.prefix_len,
            reminder: None,
        })
        .collect();
    let trace = rows.as_ref().map_or_else(
        || TraceContext {
            trace_id: zc_libs::ids::uuid_v4(),
            query_id: None,
            span_id: None,
            parent_span_id: None,
            parent_id: None,
            session_id: None,
            turn_id: None,
            attributes: None,
        },
        |rows| rows.recorder.trace_context(),
    );
    let cause = job.overflow.map(|message| request_error(message).cause);
    let mut host = ScreenHost {
        model,
        rows,
        progress,
        reminders: job.reminders,
        max_output: job.max_output,
        latest: None,
        request_started: wall_ms(),
        notice: None,
    };
    let input = CompactActiveInput {
        custom_instructions: job.instructions,
        active_entries: &entries,
        trigger: job.trigger,
        phase: job.phase,
        compact_reason: None,
        auto_compact_threshold: job
            .threshold
            .and_then(|threshold| i64::try_from(threshold).ok()),
        initial_prompt_too_long_cause: cause.as_ref(),
        source_command_id: None,
        trace_context: &trace,
    };
    let outcome = compact_active_conversation(&mut host, &input, cancel);
    let notice = host.notice.take();
    match outcome {
        Ok(result) => {
            let skipped = result.outcome == CompactAttemptOutcome::Skipped;
            let true_post = result
                .boundary
                .as_ref()
                .and_then(|boundary| boundary.true_post_compact_token_count);
            Ok(Compacted {
                display_text: result.display_text,
                skipped,
                history: result
                    .entries
                    .into_iter()
                    .filter(|entry| !entry.prefix)
                    .map(|entry| entry.message)
                    .collect(),
                boundary: result.boundary,
                true_post_compact_tokens: true_post,
                notice,
            })
        }
        Err(error) => Err(CompactFailure { error, notice }),
    }
}

/// The summary request at the screen's endpoint (the original's model port for
/// `runCompactSummaryModelRequest`): the turn's model and tools, the user's temperature and
/// top-p, no retry, the request shaped as every turn request
/// (`chat_agent::normalize_reasoning_history`).
///
/// The output limit of the request: at the screen's own endpoint it is the body's `max_tokens`
/// (unchanged since the screen's first compaction). A configured model's request (R-T3-CFG-1,
/// pinned by `lanes/t2/compact_configured_probe.ts`) carries the provider's declared headers,
/// and its body is patched by the model's option maps with the selected level and the limit
/// ([`Endpoint::option_map_fetch`], the original's `createModelOptionMapFetch` bound by
/// `resolveRequest({ options: { maxOutputTokens, reasoningLevel } })`); the limit reaches the
/// body through the max-output map only, as in the original, whose adapter gives the SDK no
/// `maxOutputTokens` (`runner-options.ts`), so no `max_tokens` is sent there.
///
/// The transport (R-T3-NET-1) is the turn's: `endpoint.network` gives both requests the
/// configured proxy and extra trust roots, and the streamed one the configured stream idle
/// limit; without a configuration all of it is empty and the requests go out as before. Pinned
/// by `lanes/t2/compact_stall_probe.ts` (idle limit 1000 ms, printout
/// `lanes/t2/scratch/compact-stall-out/1796211858302.txt`): a stalled summary stream (after the
/// headers, before them, or after a complete tool call, which the provider hands over only at
/// the stream's end) fails with `Model stream stalled: no event received for 1000ms.` about
/// 1.02 s after it began and the non-streamed fallback follows at once; that fallback has no
/// idle limit (it waited the probe's whole 5,000 ms); a stall after a committed block
/// (reasoning, then text) sends no fallback and the stall text is the failed compaction's
/// reason; the stalled stream is not sent again, even with one model retry configured.
pub struct EndpointSummaryModel {
    /// Where requests go.
    pub endpoint: Endpoint,
    /// The model.
    pub model: String,
    /// The user's sampling settings (temperature, top-p; the output limit is the request's).
    pub sampling: Sampling,
    /// The turn's tools (`ChatTools::tool_set`): the original sends the turn's tool set.
    pub tools: ToolSet,
    /// The transport (`None` is the network).
    pub fetch: Option<SharedFetch>,
}

impl EndpointSummaryModel {
    /// The request's output budget for the option maps: the request's limit (compaction always
    /// sets one), else the model's declared maximum, else 32,000 (R-T3-CFG-1).
    fn budget(&self, request: &CompactSummaryModelRequest<ModelMessage>) -> u64 {
        request
            .max_output_tokens
            .and_then(|tokens| u64::try_from(tokens).ok())
            .filter(|tokens| *tokens > 0)
            .or(self.endpoint.max_output_tokens)
            .unwrap_or(DEFAULT_SUMMARY_BUDGET)
    }

    /// The model of one request; `Err` is the text a model option map that does not compile
    /// fails it with (the turn's text, `Endpoint::option_map_fetch`). `stalled` is `Some` for
    /// the streamed request: its client has the configured idle limit, and when one is
    /// configured the transport notes a stall there (`chat_client::StallWatch`, as the turn's
    /// `run_step`); the non-streamed fallback has none (the original's has none either).
    fn language_model(
        &self,
        request: &CompactSummaryModelRequest<ModelMessage>,
        stalled: Option<&Arc<AtomicBool>>,
    ) -> Result<Arc<dyn LanguageModel>, String> {
        let network = &self.endpoint.network;
        let fetch: SharedFetch = self.fetch.clone().unwrap_or_else(|| {
            Arc::new(NetFetch::new(Client::new(
                network.client_options(stalled.is_some()),
            )))
        });
        let fetch: SharedFetch = match stalled {
            Some(stalled) if network.idle_timeout_ms.is_some() => Arc::new(StallWatch {
                inner: fetch,
                stalled: stalled.clone(),
            }),
            _ => fetch,
        };
        let fetch = self
            .endpoint
            .option_map_fetch(fetch, self.budget(request))?;
        let provider = create_openai_compatible(OpenAICompatibleProviderSettings {
            base_url: self.endpoint.base_url.clone(),
            name: PROVIDER_ID.to_string(),
            api_key: self.endpoint.api_key.clone(),
            headers: self.endpoint.provider_headers(),
            fetch: Some(fetch),
            include_usage: Some(true),
            supports_structured_outputs: Some(false),
            ..OpenAICompatibleProviderSettings::default()
        });
        Ok(Arc::new(provider.chat_model(&self.model)))
    }

    fn settings(&self, request: &CompactSummaryModelRequest<ModelMessage>) -> CallSettings {
        // A configured model's limit is written by its max-output map, never as `max_tokens`.
        let sdk_limit = self.endpoint.reasoning.is_none();
        CallSettings {
            temperature: self.sampling.temperature,
            top_p: self.sampling.top_p,
            max_output_tokens: request
                .max_output_tokens
                .filter(|_| sdk_limit)
                .map(|tokens| tokens as f64),
            ..CallSettings::default()
        }
    }
}

/// `DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS` of the original (model-token-limits.ts): the
/// budget when neither the request nor the model names one.
const DEFAULT_SUMMARY_BUDGET: u64 = 32_000;

/// A model that could not be built is a setup failure: the request never began.
fn setup_error(message: &str) -> CompactRequestError {
    CompactRequestError {
        setup_failure: true,
        ..request_error(message)
    }
}

/// The error of a failed request as compaction reads it (its message; Escape is a cancel).
fn ai_request_error(error: &AiError, cancel: &CancelToken) -> CompactRequestError {
    CompactRequestError {
        cancelled: cancel.is_cancelled() || matches!(error, AiError::Cancelled(_)),
        ..request_error(&error.message())
    }
}

/// The summary request's messages as they go to the endpoint, shaped as every turn request.
fn wire_messages(request: &CompactSummaryModelRequest<ModelMessage>) -> Vec<ModelMessage> {
    merge_leading_system_messages(normalize_reasoning_history(request.messages.clone()))
}

impl CompactSummaryModel<ModelMessage> for EndpointSummaryModel {
    fn stream_text(
        &mut self,
        request: &CompactSummaryModelRequest<ModelMessage>,
        cancel: &CancelToken,
    ) -> Result<CompactSummaryResult, CompactStreamFailure> {
        let stalled = Arc::new(AtomicBool::new(false));
        let model = self
            .language_model(request, Some(&stalled))
            .map_err(|message| CompactStreamFailure {
                error: setup_error(&message),
                committed_content_block: false,
            })?;
        // R-T3-NET-1: a stall ends the stream with the original's text (the turn's text); it is
        // never a setup failure, so the fallback follows unless a block was committed.
        let stall_text = self.endpoint.network.stalled_text();
        let stall = |failure: CompactStreamFailure| -> CompactStreamFailure {
            match stall_text
                .as_deref()
                .filter(|_| stalled.load(Ordering::SeqCst))
            {
                Some(text) => CompactStreamFailure {
                    error: CompactRequestError {
                        cancelled: failure.error.cancelled,
                        ..request_error(text)
                    },
                    ..failure
                },
                None => failure,
            }
        };
        let mut options = StreamTextOptions::new(model, wire_messages(request));
        options.allow_system_in_messages = Some(true);
        if !self.tools.is_empty() {
            options.tools = Some(self.tools.clone());
        }
        options.settings = self.settings(request);
        options.max_retries = Some(0.0);
        options.abort = cancel.clone();
        // A request refused before its stream began is a setup failure (`request_setup`): the
        // non-streamed retry must not hide it.
        let mut stream = stream_text(options).map_err(|error| CompactStreamFailure {
            error: CompactRequestError {
                setup_failure: true,
                ..ai_request_error(&error, cancel)
            },
            committed_content_block: false,
        })?;
        let mut fold = SummaryStreamFold::default();
        loop {
            match stream.next(cancel) {
                Ok(Some(part)) => {
                    if let Err(error) = fold.apply(part, cancel) {
                        return Err(stall(fold.failure(error)));
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    let error = ai_request_error(&error, cancel);
                    return Err(stall(fold.failure(error)));
                }
            }
        }
        fold.finish().map_err(stall)
    }

    fn generate_text(
        &mut self,
        request: &CompactSummaryModelRequest<ModelMessage>,
        cancel: &CancelToken,
    ) -> Result<CompactSummaryResult, CompactRequestError> {
        let model = self
            .language_model(request, None)
            .map_err(|message| setup_error(&message))?;
        let mut options = GenerateTextOptions::new(model, wire_messages(request));
        options.allow_system_in_messages = Some(true);
        if !self.tools.is_empty() {
            options.tools = Some(self.tools.clone());
        }
        options.settings = self.settings(request);
        options.max_retries = Some(0.0);
        options.abort = cancel.clone();
        let result = generate_text(options).map_err(|error| ai_request_error(&error, cancel))?;
        let step = result.final_step();
        Ok(CompactSummaryResult {
            text: result.text(),
            finish_reason: step.finish_reason.as_str().to_string(),
            raw_finish_reason: step.raw_finish_reason.clone(),
            tool_call_names: step
                .tool_calls()
                .iter()
                .map(|call| call.tool_name.clone())
                .collect(),
            usage: usage_like(&result.total_usage),
        })
    }
}

fn usage_like(usage: &LanguageModelUsage) -> TokenUsageLike {
    TokenUsageLike {
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        total_tokens: usage.total_tokens,
        reasoning_tokens: usage
            .reasoning_tokens
            .or(usage.output_token_details.reasoning_tokens),
        cache_read_tokens: usage.input_token_details.cache_read_tokens,
        cache_write_tokens: usage.input_token_details.cache_write_tokens,
    }
}

/// `applyCompactSummaryStreamEvent` for a stream without provider block boundaries (the
/// OpenAI-compatible endpoint has none): text is kept per block and committed at its end; a
/// finished text, reasoning or tool-input block, or a tool call, commits a content block.
#[derive(Debug, Default)]
pub struct SummaryStreamFold {
    pending: Vec<(String, String)>,
    text: String,
    committed: bool,
    tool_calls: Vec<(String, String)>,
    finish: Option<(String, Option<String>, TokenUsageLike)>,
}

impl SummaryStreamFold {
    /// Applies one stream part; `Err` for an error or abort part.
    pub fn apply(
        &mut self,
        part: TextStreamPart,
        cancel: &CancelToken,
    ) -> Result<(), CompactRequestError> {
        match part {
            TextStreamPart::TextStart { id, .. } => self.pending.push((id, String::new())),
            TextStreamPart::TextDelta { id, text, .. } => {
                match self.pending.iter_mut().find(|(open, _)| *open == id) {
                    Some((_, pending)) => pending.push_str(&text),
                    None => self.pending.push((id, text)),
                }
            }
            TextStreamPart::TextEnd { id, .. } => {
                if let Some(index) = self.pending.iter().position(|(open, _)| *open == id) {
                    let (_, text) = self.pending.remove(index);
                    self.text.push_str(&text);
                }
                self.committed = true;
            }
            TextStreamPart::ReasoningEnd { .. } | TextStreamPart::ToolInputEnd { .. } => {
                self.committed = true;
            }
            TextStreamPart::ToolCall(call) => {
                self.committed = true;
                if !self
                    .tool_calls
                    .iter()
                    .any(|(id, _)| *id == call.tool_call_id)
                {
                    self.tool_calls
                        .push((call.tool_call_id.clone(), call.tool_name.clone()));
                }
            }
            TextStreamPart::FinishStep {
                finish_reason,
                raw_finish_reason,
                usage,
                ..
            } => {
                self.finish.get_or_insert((
                    finish_reason.as_str().to_string(),
                    raw_finish_reason,
                    usage_like(&usage),
                ));
            }
            TextStreamPart::Finish {
                finish_reason,
                raw_finish_reason,
                total_usage,
            } => {
                self.finish.get_or_insert((
                    finish_reason.as_str().to_string(),
                    raw_finish_reason,
                    usage_like(&total_usage),
                ));
            }
            TextStreamPart::Error { error } => return Err(ai_request_error(&error, cancel)),
            TextStreamPart::Abort { reason } => {
                return Err(CompactRequestError {
                    cancelled: true,
                    ..request_error(reason.as_deref().unwrap_or("Turn was cancelled."))
                });
            }
            _ => {}
        }
        Ok(())
    }

    /// The failure of a stream that broke off with `error`.
    pub fn failure(&self, error: CompactRequestError) -> CompactStreamFailure {
        CompactStreamFailure {
            error,
            committed_content_block: self.committed,
        }
    }

    /// The stream ended: the answer, or the original's two stream checks ("Compact summary
    /// stream ended before finish", "... without a complete provider response": no committed
    /// block and no stop reason).
    pub fn finish(self) -> Result<CompactSummaryResult, CompactStreamFailure> {
        let Some((finish_reason, raw_finish_reason, usage)) = self.finish.clone() else {
            return Err(self.failure(request_error("Compact summary stream ended before finish")));
        };
        let raw_stop = raw_finish_reason
            .as_deref()
            .is_some_and(|raw| !raw.trim().is_empty());
        let unified = finish_reason.trim().to_lowercase();
        if !self.committed && !raw_stop && (unified.is_empty() || unified == "other") {
            return Err(self.failure(request_error(
                "Compact summary stream ended without a complete provider response",
            )));
        }
        Ok(CompactSummaryResult {
            text: self.text,
            finish_reason,
            raw_finish_reason,
            tool_call_names: self.tool_calls.into_iter().map(|(_, name)| name).collect(),
            usage,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use zc_aisdk::fetch::{Canned, CannedFetch};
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

    /// R27 (the user's order): the settings, their thresholds and labels.
    #[test]
    fn auto_compact_settings_parse_and_scale_the_window() {
        let cases = [
            ("95", AutoCompact::Percent(95)),
            ("90%", AutoCompact::Percent(90)),
            ("  80 ", AutoCompact::Percent(80)),
            ("75%", AutoCompact::Percent(75)),
            ("OFF", AutoCompact::Off),
            (" Off ", AutoCompact::Off),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_auto_compact(text), Ok(expected), "{text}");
        }
        for bad in ["50", "95%%", "100", "", "on", "9 5", "%"] {
            let error = parse_auto_compact(bad).expect_err(bad);
            assert!(
                error.contains("75, 80, 90, 95") && error.contains("off"),
                "{error}"
            );
        }
        assert_eq!(AUTO_COMPACT_DEFAULT, AutoCompact::Percent(95));
        assert_eq!(CompactPolicy::new().auto_compact(), AUTO_COMPACT_DEFAULT);
        assert_eq!(auto_compact_label(AutoCompact::Percent(95)), "95%");
        assert_eq!(auto_compact_label(AutoCompact::Off), "off");
        let windows = [
            (204_800, [153_600, 163_840, 184_320, 194_560], 203_800),
            (24_000, [18_000, 19_200, 21_600, 22_800], 23_000),
            (8_192, [6_144, 6_553, 7_372, 7_782], 7_192),
        ];
        for (window, thresholds, full) in windows {
            for (percent, threshold) in [75, 80, 90, 95].into_iter().zip(thresholds) {
                assert_eq!(
                    auto_compact_threshold(window, AutoCompact::Percent(percent)),
                    Some(threshold),
                    "{window} at {percent}"
                );
            }
            assert_eq!(auto_compact_threshold(window, AutoCompact::Off), None);
            assert_eq!(context_full_limit(window), full);
        }
        assert_eq!(context_full_limit(1_000), 1);
        assert_eq!(context_full_limit(0), 1);
    }

    /// R27: the decision under every setting, the guard at the window minus 1,000, the breaker.
    #[test]
    fn the_setting_decides_compaction_and_the_guard() {
        let history = history("Read done.");
        // Measured tokens = usage input + output 1 + 5 estimated after the answer.
        let input = |window: u64, tokens: u64| DecideInput {
            history: &history,
            window,
            max_output: None,
            last_answer: Some(LastAnswerUsage {
                message_index: 2,
                input_tokens: tokens - 6,
                output_tokens: 1,
                total_tokens: None,
            }),
        };
        let mut policy = CompactPolicy::new();
        let due = |tokens, threshold| ContextDecision::CompactDue { tokens, threshold };
        let full = |tokens, window| ContextDecision::ContextFull { tokens, window };
        assert_eq!(
            policy.decide_with_setting(input(204_800, 194_559)),
            ContextDecision::Fine
        );
        assert_eq!(
            policy.decide_with_setting(input(204_800, 194_560)),
            due(194_560, 194_560)
        );
        assert_eq!(
            policy.decide_with_setting(input(204_800, 204_000)),
            due(204_000, 194_560)
        );
        for (percent, threshold) in [(90, 184_320), (80, 163_840), (75, 153_600)] {
            policy.set_auto_compact(AutoCompact::Percent(percent));
            assert_eq!(
                policy.decide_with_setting(input(204_800, threshold - 1)),
                ContextDecision::Fine
            );
            assert_eq!(
                policy.decide_with_setting(input(204_800, threshold)),
                due(threshold, threshold)
            );
            assert!(policy.reactive_allowed());
        }
        // A window whose percentage lies above the full limit compacts at the limit.
        policy.set_auto_compact(AutoCompact::Percent(95));
        assert_eq!(
            policy.decide_with_setting(input(8_192, 7_191)),
            ContextDecision::Fine
        );
        assert_eq!(
            policy.decide_with_setting(input(8_192, 7_192)),
            due(7_192, 7_192)
        );
        assert_eq!(
            policy.decide_with_setting(input(24_000, 22_800)),
            due(22_800, 22_800)
        );

        // Off: never compacts; the guard stops a full context.
        policy.set_auto_compact(AutoCompact::Off);
        assert_eq!(policy.auto_compact(), AutoCompact::Off);
        assert!(!policy.reactive_allowed());
        assert_eq!(
            policy.decide_with_setting(input(204_800, 203_799)),
            ContextDecision::Fine
        );
        assert_eq!(
            policy.decide_with_setting(input(204_800, 203_800)),
            full(203_800, 204_800)
        );
        assert_eq!(
            policy.decide_with_setting(input(24_000, 23_000)),
            full(23_000, 24_000)
        );
        assert_eq!(
            policy.decide_with_setting(input(8_192, 7_192)),
            full(7_192, 8_192)
        );

        // The breaker open (3 failures): no automatic compaction, the guard at the limit.
        let mut policy = CompactPolicy::new();
        for _ in 0..3 {
            policy.record_failure();
        }
        assert_eq!(
            policy.decide_with_setting(input(204_800, 200_000)),
            ContextDecision::Fine
        );
        assert_eq!(
            policy.decide_with_setting(input(204_800, 203_800)),
            full(203_800, 204_800)
        );
        policy.record_success();
        assert_eq!(
            policy.decide_with_setting(input(204_800, 203_800)),
            due(203_800, 194_560)
        );
        // Too short to compact under a percentage: the request goes (the server decides).
        let short = DecideInput {
            history: &history[..2],
            ..input(204_800, 203_800)
        };
        assert_eq!(policy.decide_with_setting(short), ContextDecision::Fine);
    }

    /// R27: the guard's line.
    #[test]
    fn the_context_full_line_names_the_way_out() {
        assert_eq!(
            context_full_text(198_900, 204_800, AutoCompact::Off),
            "Context is full (198,900 of 204,800 tokens). Automatic compaction is off. Type \
             /compact to summarize the conversation, or /autocompact 95 to turn it on."
        );
        assert_eq!(
            context_full_text(23_000, 24_000, AutoCompact::Percent(95)),
            "Context is full (23,000 of 24,000 tokens) and automatic compaction failed 3 times. \
             Type /compact to try again."
        );
        assert_eq!(
            context_full_text(7_192, 8_192, AutoCompact::Off),
            "Context is full (7,192 of 8,192 tokens). Automatic compaction is off. Type \
             /compact to summarize the conversation, or /autocompact 95 to turn it on."
        );
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000_000), "1,000,000");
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

    fn finish(reason: zc_aisdk::types::UnifiedFinishReason) -> TextStreamPart {
        TextStreamPart::Finish {
            finish_reason: reason,
            raw_finish_reason: None,
            total_usage: Box::new(LanguageModelUsage {
                input_tokens: Some(900),
                output_tokens: Some(40),
                total_tokens: Some(940),
                ..LanguageModelUsage::default()
            }),
        }
    }

    fn text_part(kind: &str, text: &str) -> TextStreamPart {
        let id = "t".to_string();
        match kind {
            "start" => TextStreamPart::TextStart {
                id,
                provider_metadata: None,
            },
            "end" => TextStreamPart::TextEnd {
                id,
                provider_metadata: None,
            },
            _ => TextStreamPart::TextDelta {
                id,
                text: text.to_string(),
                provider_metadata: None,
            },
        }
    }

    /// `applyCompactSummaryStreamEvent` and the two stream checks of
    /// `runCompactSummaryModelRequest` (compact-summary-model-request.ts:93-103): text counts
    /// at its block's end; no finish, or a finish `other` without a committed block, fails;
    /// an error after a committed block forbids the non-streamed retry.
    #[test]
    fn the_summary_stream_is_folded_as_the_original() {
        use zc_aisdk::types::UnifiedFinishReason;
        let cancel = CancelToken::new();
        let fold = |parts: Vec<TextStreamPart>| {
            let mut fold = SummaryStreamFold::default();
            for part in parts {
                if let Err(error) = fold.apply(part, &cancel) {
                    return Err(fold.failure(error));
                }
            }
            fold.finish()
        };
        let answer = fold(vec![
            text_part("start", ""),
            text_part("delta", "Sum"),
            text_part("delta", "mary"),
            text_part("end", ""),
            finish(UnifiedFinishReason::Stop),
        ])
        .expect("an answer");
        assert_eq!(
            (answer.text.as_str(), answer.finish_reason.as_str()),
            ("Summary", "stop")
        );
        assert_eq!(answer.usage.total_tokens, Some(940));
        // Text without its block end is not committed.
        let open = fold(vec![
            text_part("start", ""),
            text_part("delta", "x"),
            finish(UnifiedFinishReason::Stop),
        ])
        .expect("a stop reason accepts it");
        assert_eq!(open.text, "");
        let no_finish = fold(vec![text_part("start", ""), text_part("end", "")]).unwrap_err();
        assert_eq!(
            (
                no_finish.error.message.as_str(),
                no_finish.committed_content_block
            ),
            ("Compact summary stream ended before finish", true)
        );
        let empty = fold(vec![finish(UnifiedFinishReason::Other)]).unwrap_err();
        assert_eq!(
            (empty.error.message.as_str(), empty.committed_content_block),
            (
                "Compact summary stream ended without a complete provider response",
                false
            )
        );
        let broken = fold(vec![
            text_part("start", ""),
            text_part("end", ""),
            TextStreamPart::Error {
                error: AiError::Message("socket closed".to_string()),
            },
        ])
        .unwrap_err();
        assert!(broken.committed_content_block);
        assert!(!broken.error.cancelled);
        let aborted = fold(vec![TextStreamPart::Abort { reason: None }]).unwrap_err();
        assert!(aborted.error.cancelled && !aborted.committed_content_block);
    }

    const SUMMARY_TEXT: &str = "<summary>The summary.</summary>";

    fn summary_sse() -> Canned {
        let chunk = |delta: Value, finish: Value, usage: Option<Value>| {
            let mut body = json!({
                "id": "c1", "object": "chat.completion.chunk", "created": 1, "model": "m",
                "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
            });
            if let Some(usage) = usage {
                body["usage"] = usage;
            }
            format!("data: {body}\n\n")
        };
        let usage = json!({"prompt_tokens": 100, "completion_tokens": 5, "total_tokens": 105});
        let text = [
            chunk(
                json!({"role": "assistant", "content": SUMMARY_TEXT}),
                Value::Null,
                None,
            ),
            chunk(json!({}), json!("stop"), Some(usage)),
            "data: [DONE]\n\n".to_string(),
        ]
        .concat();
        Canned::ok(&[("content-type", "text/event-stream")], &text)
    }

    fn summary_json() -> Canned {
        let body = json!({
            "id": "c1", "object": "chat.completion", "created": 1, "model": "m",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": SUMMARY_TEXT},
                "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 100, "completion_tokens": 5, "total_tokens": 105},
        });
        Canned::ok(&[("content-type", "application/json")], &body.to_string())
    }

    fn summary_model(
        endpoint: Endpoint,
        sampling: Sampling,
        fetch: SharedFetch,
    ) -> EndpointSummaryModel {
        EndpointSummaryModel {
            endpoint,
            model: "m1".to_string(),
            sampling,
            tools: vec![(
                "Read".to_string(),
                zc_aisdk::tools::tool(
                    Some("Reads a file."),
                    json!({"type": "object", "properties": {"file_path": {"type": "string"}},
                        "required": ["file_path"]}),
                ),
            )],
            fetch: Some(fetch),
        }
    }

    /// One streamed summary request, then its non-streamed fallback, with `max_output_tokens`;
    /// the requests the transport received.
    fn summary_requests(
        endpoint: Endpoint,
        sampling: Sampling,
        max_output_tokens: i64,
    ) -> Vec<zc_aisdk::fetch::FetchRequest> {
        let fetch = CannedFetch::new(vec![summary_sse(), summary_json()]);
        let mut model = summary_model(endpoint, sampling, fetch.clone());
        let request = CompactSummaryModelRequest {
            messages: vec![user("Say hi"), assistant("Hi."), user("Summarize.")],
            max_output_tokens: Some(max_output_tokens),
            call_cause:
                zc_core::runtime::methods::compact_summary_model_request::CompactCallCause::Initial,
        };
        let cancel = CancelToken::new();
        let streamed = model
            .stream_text(&request, &cancel)
            .expect("streamed summary");
        assert_eq!(streamed.text, SUMMARY_TEXT);
        let generated = model
            .generate_text(&request, &cancel)
            .expect("generated summary");
        assert_eq!(generated.text, SUMMARY_TEXT);
        fetch.requests()
    }

    fn header_lines(request: &zc_aisdk::fetch::FetchRequest) -> Vec<String> {
        request
            .headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect()
    }

    /// R-T3-CFG-1: the summary request at the screen's own endpoint (no declared headers, no
    /// option maps) is the one sent before the configured model's headers and maps existed.
    /// URL, headers and both bodies were printed by this test on the code before the change.
    #[test]
    fn the_screens_own_summary_request_is_unchanged() {
        let sampling = Sampling {
            temperature: Some(0.5),
            top_p: Some(0.95),
            max_tokens: Some(3000),
        };
        let endpoint = Endpoint::new("http://127.0.0.1:9/v1/", Some("k-own".to_string()));
        let requests = summary_requests(endpoint, sampling, 3000);
        assert_eq!(requests.len(), 2);
        let history = r#""messages":[{"role":"user","content":"Say hi"},{"role":"assistant","content":"Hi."},{"role":"user","content":"Summarize."}],"tools":[{"type":"function","function":{"name":"Read","description":"Reads a file.","parameters":{"type":"object","properties":{"file_path":{"type":"string"}},"required":["file_path"]}}}],"tool_choice":"auto""#;
        let head = r#"{"model":"m1","max_tokens":3000,"temperature":0.5,"top_p":0.95,"#;
        let expected = [
            (
                "ai-sdk/openai-compatible/2.0.60",
                format!(
                    r#"{head}{history},"stream":true,"stream_options":{{"include_usage":true}}}}"#
                ),
            ),
            ("ai/6.0.193", format!("{head}{history}}}")),
        ];
        for (request, (agent, body)) in requests.iter().zip(expected) {
            assert_eq!(request.url, "http://127.0.0.1:9/v1/chat/completions");
            assert_eq!(request.method, "POST");
            assert_eq!(
                header_lines(request),
                [
                    "authorization: Bearer k-own".to_string(),
                    "content-type: application/json".to_string(),
                    format!("user-agent: {agent} ai-sdk/provider-utils/4.0.39 runtime/node.js/26"),
                ]
            );
            assert_eq!(request.body.as_deref(), Some(body.as_str()));
        }
    }

    /// The probe's provider `local` (key `k-probe`, headers `X-Probe-One: 1`,
    /// `x-probe-two: two`, the level and max-output maps of lanes/t2/compact_configured_probe.ts).
    fn configured_endpoint(max: u64, level: &str) -> Endpoint {
        Endpoint {
            provider_id: "local".to_string(),
            headers: vec![
                ("X-Probe-One".to_string(), "1".to_string()),
                ("x-probe-two".to_string(), "two".to_string()),
            ],
            reasoning: Some(crate::chat_config::ReasoningRule {
                levels: ["off", "low", "high"].map(str::to_string).to_vec(),
                level: Some(level.to_string()),
                level_map: r#"{"reasoning_effort":reasoningLevel}"#.to_string(),
                max_output_tokens_map: r#"{"max_completion_tokens":maxOutputTokens}"#.to_string(),
            }),
            max_output_tokens: Some(max),
            ..Endpoint::new("http://127.0.0.1:9/v1", Some("k-probe".to_string()))
        }
    }

    /// The body's keys in order and the body without `messages` and `tools`.
    fn body_shape(request: &zc_aisdk::fetch::FetchRequest) -> (Vec<String>, Value) {
        let body: Value =
            serde_json::from_str(request.body.as_deref().unwrap_or_default()).expect("JSON body");
        let object = body.as_object().expect("object body");
        let keys = object.keys().cloned().collect();
        let fields = object
            .iter()
            .filter(|(key, _)| *key != "messages" && *key != "tools")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        (keys, Value::Object(fields))
    }

    fn assert_declared_headers(request: &zc_aisdk::fetch::FetchRequest) {
        assert_eq!(request.url, "http://127.0.0.1:9/v1/chat/completions");
        assert_eq!(request.header("authorization"), Some("Bearer k-probe"));
        assert_eq!(request.header("content-type"), Some("application/json"));
        assert_eq!(request.header("x-probe-one"), Some("1"));
        assert_eq!(request.header("x-probe-two"), Some("two"));
    }

    /// R-T3-CFG-1: a configured model's summary request carries the provider's declared headers
    /// and the model's level and max-output fields with the request's budget, and no
    /// `max_tokens`. Pinned by lanes/t2/compact_configured_probe.ts (printout
    /// lanes/t2/scratch/compact-cfg-out/1796192271160.txt): streamed request req3 (m1, max 4096,
    /// level high), req7 (m2, max 64000, level low: the summary's 20,000), fallback req13 (m1,
    /// level off, after an empty stream); each with `authorization: Bearer k-probe`,
    /// `x-probe-one: 1`, `x-probe-two: two`. The original's identifying headers are not sent
    /// (answer 5 of lanes/t4/BRIEF-2.md).
    #[test]
    fn a_configured_models_summary_request_carries_its_headers_and_levels() {
        let streamed_keys = [
            "model",
            "messages",
            "tools",
            "tool_choice",
            "stream",
            "stream_options",
            "reasoning_effort",
            "max_completion_tokens",
        ];
        let fallback_keys = [
            "model",
            "messages",
            "tools",
            "tool_choice",
            "reasoning_effort",
            "max_completion_tokens",
        ];
        // m1: the request's budget as compaction computes it for a 4096-token model.
        let budget =
            zc_core::runtime::methods::compact_active::cap_compact_summary_max_output_tokens(Some(
                4096,
            ));
        assert_eq!(budget, 4096);
        let requests = summary_requests(
            configured_endpoint(4096, "high"),
            Sampling::default(),
            budget,
        );
        assert_eq!(requests.len(), 2);
        requests.iter().for_each(assert_declared_headers);
        let (keys, fields) = body_shape(&requests[0]);
        assert_eq!(keys, streamed_keys);
        assert_eq!(
            fields,
            json!({"model": "m1", "tool_choice": "auto", "stream": true,
                "stream_options": {"include_usage": true}, "reasoning_effort": "high",
                "max_completion_tokens": 4096})
        );
        let (keys, fields) = body_shape(&requests[1]);
        assert_eq!(keys, fallback_keys);
        assert_eq!(
            fields,
            json!({"model": "m1", "tool_choice": "auto", "reasoning_effort": "high",
                "max_completion_tokens": 4096})
        );
        // The fallback of req13 (level off).
        let requests = summary_requests(
            configured_endpoint(4096, "off"),
            Sampling::default(),
            budget,
        );
        let (_, fields) = body_shape(&requests[1]);
        assert_eq!(fields["reasoning_effort"], "off");

        // m2 through the whole compaction: the job's model limit 64000, the summary's 20,000.
        let endpoint = configured_endpoint(64000, "low");
        let fetch = CannedFetch::new(vec![summary_sse()]);
        let mut model = summary_model(endpoint.clone(), Sampling::default(), fetch.clone());
        let messages = vec![
            ModelMessage::System {
                content: "You are a coding agent.".to_string(),
                provider_options: None,
            },
            user("Say hi"),
            assistant("Hi."),
            user("Say hi again"),
            assistant("Hi again."),
        ];
        let job = CompactJob {
            trigger: CompactTrigger::Manual,
            phase: None,
            instructions: None,
            messages: &messages,
            prefix_len: 1,
            threshold: None,
            max_output: endpoint.max_output_tokens,
            overflow: None,
            reminders: CompactReminders::default(),
        };
        let compacted = compact(job, &mut model, None, &mut |_| {}, &CancelToken::new())
            .unwrap_or_else(|failure| panic!("compaction failed: {:?}", failure.error));
        assert!(!compacted.skipped);
        let requests = fetch.requests();
        assert_eq!(requests.len(), 1);
        assert_declared_headers(&requests[0]);
        let (keys, fields) = body_shape(&requests[0]);
        assert_eq!(keys, streamed_keys);
        assert_eq!(
            fields,
            json!({"model": "m1", "tool_choice": "auto", "stream": true,
                "stream_options": {"include_usage": true}, "reasoning_effort": "low",
                "max_completion_tokens": 20000})
        );
    }

    /// How the stand-in answers the streamed summary request (the stream modes of
    /// lanes/t2/compact_stall_probe.ts).
    #[derive(Clone, Copy, Debug)]
    enum StallMode {
        /// SSE headers and one role delta, then nothing (`stall`).
        AfterHeaders,
        /// No response at all (`hang`).
        BeforeHeaders,
        /// SSE headers, a role delta and one complete tool call `Read`, then nothing
        /// (`tool-stall`).
        AfterToolCall,
        /// SSE headers, a role delta, one `reasoning_content` and one `content` delta, then
        /// nothing (`reason-stall`: the reasoning block is committed when the text begins).
        AfterCommittedBlock,
    }

    /// One HTTP request's body (the head read up to its blank line, then `content-length`
    /// bytes); `None` when the peer closed or the read timed out first.
    fn read_request(stream: &mut std::net::TcpStream) -> Option<String> {
        use std::io::Read;
        let mut seen = Vec::new();
        let mut buf = [0u8; 8192];
        let head_end = loop {
            let n = stream.read(&mut buf).ok().filter(|n| *n > 0)?;
            seen.extend_from_slice(&buf[..n]);
            if let Some(at) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
                break at + 4;
            }
        };
        let head = String::from_utf8_lossy(&seen[..head_end]).to_lowercase();
        let length: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(0);
        while seen.len() < head_end + length {
            let n = stream.read(&mut buf).ok().filter(|n| *n > 0)?;
            seen.extend_from_slice(&buf[..n]);
        }
        Some(String::from_utf8_lossy(&seen[head_end..]).into_owned())
    }

    /// The requests a stand-in endpoint received: streamed or not, and when (since it began).
    type Arrivals = Vec<(bool, Duration)>;

    /// A stand-in endpoint on 127.0.0.1: the streamed summary request is answered as `mode`
    /// says and held open until the client lets it go (end of file, at most 20 s); the
    /// non-streamed one gets the summary after `fallback_delay`, then the connection closes.
    /// The thread ends once `done` is set and no connection waits.
    fn stalling_endpoint(
        mode: StallMode,
        fallback_delay: Duration,
    ) -> (u16, Arc<AtomicBool>, std::thread::JoinHandle<Arrivals>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        listener.set_nonblocking(true).expect("nonblocking");
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        let event = |delta: Value| {
            let line = format!(
                "data: {}\n\n",
                json!({"id": "c1", "object": "chat.completion.chunk", "created": 1, "model": "m1",
                    "choices": [{"index": 0, "delta": delta, "finish_reason": null}]})
            );
            format!("{:x}\r\n{line}\r\n", line.len())
        };
        let mut head = String::new();
        if !matches!(mode, StallMode::BeforeHeaders) {
            head.push_str("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n");
            head.push_str("transfer-encoding: chunked\r\n\r\n");
            head.push_str(&event(json!({"role": "assistant", "content": ""})));
        }
        match mode {
            StallMode::AfterToolCall => head.push_str(&event(json!({"tool_calls": [{
                "index": 0, "id": "call_1", "type": "function",
                "function": {"name": "Read", "arguments": "{\"file_path\":\"/x\"}"}}]}))),
            StallMode::AfterCommittedBlock => {
                head.push_str(&event(json!({"reasoning_content": "think"})));
                head.push_str(&event(json!({"content": "partial"})));
            }
            StallMode::AfterHeaders | StallMode::BeforeHeaders => {}
        }
        let summary = json!({
            "id": "c1", "object": "chat.completion", "created": 1, "model": "m1",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": SUMMARY_TEXT},
                "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 100, "completion_tokens": 5, "total_tokens": 105},
        })
        .to_string();
        let handle = std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let mut seen = Vec::new();
            loop {
                let mut stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if stop.load(Ordering::SeqCst) {
                            return seen;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(error) => panic!("accept: {error}"),
                };
                stream.set_nonblocking(false).expect("blocking");
                stream
                    .set_read_timeout(Some(Duration::from_secs(20)))
                    .expect("read timeout");
                let Some(body) = read_request(&mut stream) else {
                    continue;
                };
                let streamed = body.contains(r#""stream":true"#);
                seen.push((streamed, started.elapsed()));
                if streamed {
                    let _ = stream.write_all(head.as_bytes());
                    let mut sink = [0u8; 1024];
                    while matches!(stream.read(&mut sink), Ok(n) if n > 0) {}
                } else {
                    std::thread::sleep(fallback_delay);
                    let _ = stream.write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{summary}",
                            summary.len()
                        )
                        .as_bytes(),
                    );
                }
            }
        });
        (port, done, handle)
    }

    /// R-T3-NET-1: the summary request with a configured stream idle limit of 1000 ms, against
    /// a stand-in on 127.0.0.1 that stalls as lanes/t2/compact_stall_probe.ts's server did
    /// (printout lanes/t2/scratch/compact-stall-out/1796211858302.txt). The original: a stall
    /// after the headers (`stall-ok`), before them (`hang-ok`) or after a complete tool call
    /// (`tool-stall`) is followed about 1 s later by the non-streamed fallback, and the summary
    /// is the fallback's; after a committed block (`reason-stall`) no fallback is sent and the
    /// failure is `Model stream stalled: no event received for 1000ms.`; the fallback has no
    /// idle limit (`stall-hang` waited 5000 ms; here it answers after 2500 ms, 2.5 times the
    /// limit, and the summary arrives). The stand-in thread is joined in every case.
    #[test]
    fn a_stalled_summary_stream_ends_as_the_originals() {
        use crate::chat_client::EndpointNetwork;
        use zc_core::runtime::methods::compact_summary_model_request::{
            CompactCallCause, run_compact_summary_model_request,
        };
        let stalled = "Model stream stalled: no event received for 1000ms.";
        let cases = [
            ("stall-ok", StallMode::AfterHeaders, 0, Ok(SUMMARY_TEXT), 2),
            ("hang-ok", StallMode::BeforeHeaders, 0, Ok(SUMMARY_TEXT), 2),
            (
                "tool-stall",
                StallMode::AfterToolCall,
                0,
                Ok(SUMMARY_TEXT),
                2,
            ),
            (
                "reason-stall",
                StallMode::AfterCommittedBlock,
                0,
                Err(stalled),
                1,
            ),
            (
                "slow-fallback",
                StallMode::AfterHeaders,
                2500,
                Ok(SUMMARY_TEXT),
                2,
            ),
        ];
        for (name, mode, delay_ms, expected, requests) in cases {
            let (port, done, server) = stalling_endpoint(mode, Duration::from_millis(delay_ms));
            let mut model = EndpointSummaryModel {
                endpoint: Endpoint {
                    network: EndpointNetwork {
                        idle_timeout_ms: Some(1000),
                        ..EndpointNetwork::default()
                    },
                    ..Endpoint::new(
                        &format!("http://127.0.0.1:{port}/v1"),
                        Some("k-stall".to_string()),
                    )
                },
                model: "m1".to_string(),
                sampling: Sampling::default(),
                tools: ToolSet::new(),
                fetch: None,
            };
            let request = CompactSummaryModelRequest {
                messages: vec![user("Say hi"), assistant("Hi."), user("Summarize.")],
                max_output_tokens: Some(3000),
                call_cause: CompactCallCause::Initial,
            };
            let outcome =
                run_compact_summary_model_request(&mut model, &request, &CancelToken::new());
            done.store(true, Ordering::SeqCst);
            let seen = server.join().expect("the stand-in ends");
            assert_eq!(
                outcome
                    .map(|result| result.text)
                    .map_err(|error| error.message),
                expected.map(str::to_string).map_err(str::to_string),
                "{name}"
            );
            let kinds: Vec<bool> = seen.iter().map(|(streamed, _)| *streamed).collect();
            assert_eq!(kinds, [true, false][..requests], "{name}");
            if requests == 2 {
                let gap = seen[1].1 - seen[0].1;
                assert!(
                    gap >= Duration::from_millis(950) && gap < Duration::from_secs(10),
                    "{name}: the fallback {gap:?} after the stream"
                );
            }
        }
    }
}
