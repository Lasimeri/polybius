//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/compact-active.ts`: one compaction
//! of the active conversation. Select the rounds (manual: all; automatic and reactive: keep the
//! last round), write the timeline row (`started`, `retrying`, then `completed`, `skipped`,
//! `failed` or `interrupted`, one operation), send the summary request (streamed, one
//! non-streamed fallback), retry when it is too long (keep more recent rounds for automatic and
//! reactive, drop the oldest rounds of a manual one), check the answer (no tool call, a
//! non-empty summary), build the new history (prefix, summary, kept rounds, reminders), persist
//! the summary with its boundary, and answer "Compacted". An automatic compaction tries up to 3
//! times when the error is retryable.
//!
//! Differences: the runtime is a [`CompactActiveHost`] (the request messages, the model, the
//! timeline, the reminders, the summary entry, the saved tail, persistence, ids and time); its
//! history entries are generic ([`CompactPostEntry`]). Not ported, because the port's screen has
//! none of them: MCP initialisation, tool search and deferred tools (the tool announcement and
//! discovered tools; `preCompactDiscoveredTools` is always empty), media projection and the
//! media-too-large retry (the screen sends no media), output-token continuation entries,
//! session events, logging and telemetry. The tools of the request are the host's (the turn's
//! whole tool set, as the original sends when tool search is off).

use zc_contracts::compact::index::{
    CompactBoundaryPayload, CompactPhase, CompactReason, CompactTimelineDisplay,
    CompactTimelinePayload, CompactTimelineStatus, CompactTrigger,
};
use zc_contracts::errors::index::{CoreError, CreateCoreErrorOptions, create_core_error};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

use super::compact_active_helpers::{
    create_compact_context_exceeded_finish_error, create_compact_prompt_too_long_error,
    format_compact_summary_or_throw,
};
use super::compact_summary_model_request::{
    CompactCallCause, CompactRequestError, CompactSummaryModel, CompactSummaryModelRequest,
    CompactSummaryResult, is_model_context_exceeded_error, run_compact_summary_model_request,
};
use crate::compact::manual::{
    BuildManualCompactBoundaryInput, TokenUsageLike, build_manual_compact_boundary,
    get_usage_total_tokens,
};
use crate::compact::policy::MAX_OUTPUT_TOKENS_FOR_SUMMARY;
use crate::compact::prompt::{
    CompactSummaryMessageOptions, build_compact_prompt, build_compact_summary_message,
};
use crate::runtime::helpers::compact::{
    CompactFailureError, CompactPostEntry, build_post_compact_runtime_entries,
    compact_failure_reason_from_error, default_compact_phase_for_trigger,
    default_compact_reason_for_trigger,
};
use crate::runtime::helpers::compact_preservation::PersistedCompactTail;
use crate::runtime::helpers::compact_selection::{
    CompactEntrySelection, PromptTooLongCause, estimate_runtime_entry_tokens,
    get_runtime_entries_to_summarize, has_enough_runtime_entries_to_compact,
    select_compact_entries, select_compact_entries_after_prompt_too_long,
    select_compact_entries_for_initial_prompt_too_long,
    truncate_compact_summary_request_entries_after_prompt_too_long,
};

/// Automatic compaction tries the summary this many times.
pub const AUTO_COMPACT_MAX_ATTEMPTS: i64 = 3;
/// The answer of a compaction that ran.
pub const COMPACTED_DISPLAY_TEXT: &str = "Compacted";
/// The answer of a compaction with nothing to do (just compacted, or too little history).
pub const COMPACT_SKIPPED_DISPLAY_TEXT: &str = "Context is up to date; no compression needed";

/// What one compaction is asked to do (`compactActiveConversation`'s arguments).
#[derive(Debug, Clone)]
pub struct CompactActiveInput<'a, E> {
    /// `/compact <instructions>`.
    pub custom_instructions: Option<&'a str>,
    /// The active history (context prefix first).
    pub active_entries: &'a [E],
    /// What started it.
    pub trigger: CompactTrigger,
    /// Where in the turn (default by trigger).
    pub phase: Option<CompactPhase>,
    /// Why (default by trigger).
    pub compact_reason: Option<CompactReason>,
    /// The automatic threshold, for `willRetriggerNextTurn`.
    pub auto_compact_threshold: Option<i64>,
    /// A reactive compaction's overflow error.
    pub initial_prompt_too_long_cause: Option<&'a PromptTooLongCause>,
    /// The command input that started it.
    pub source_command_id: Option<String>,
    /// The turn's trace.
    pub trace_context: &'a TraceContext,
}

/// `CompactAttemptOutcome` of an attempt that did not fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactAttemptOutcome {
    /// A boundary was written.
    Compacted,
    /// Nothing to compact.
    Skipped,
}

/// The result of [`compact_active_conversation`].
#[derive(Debug, Clone, PartialEq)]
pub struct CompactActiveResult<E> {
    /// "Compacted" or the skip text.
    pub display_text: &'static str,
    /// The history to continue with.
    pub entries: Vec<E>,
    /// Compacted or skipped.
    pub outcome: CompactAttemptOutcome,
    /// The summary answer's total tokens (compacted) or the estimate before (skipped).
    pub token_count: i64,
    /// The boundary of a compaction that ran.
    pub boundary: Option<CompactBoundaryPayload>,
}

/// Why a compaction did not finish.
#[derive(Debug, Clone)]
pub enum CompactActiveError {
    /// The turn was cancelled; the text is the cancel reason.
    Cancelled(String),
    /// It failed.
    Failed(CompactFailureError),
}

impl CompactActiveError {
    /// The error's message.
    pub fn message(&self) -> &str {
        match self {
            CompactActiveError::Cancelled(reason) => reason,
            CompactActiveError::Failed(error) => error.message(),
        }
    }
}

/// The summary a finished compaction persists (`persistCompactSummary`'s arguments).
#[derive(Debug, Clone, Copy)]
pub struct CompactSummaryRecord<'a, E> {
    /// The new summary message.
    pub summary_message_id: &'a str,
    /// Its content (the summary message the model reads).
    pub content: &'a str,
    /// The cleaned summary.
    pub summary: &'a str,
    /// The boundary.
    pub boundary: &'a CompactBoundaryPayload,
    /// The operation of the timeline row.
    pub operation_id: &'a str,
    /// The reminders after the summary (each a message of its own).
    pub post_compact_reminder_entries: &'a [E],
    /// The summary answer's usage.
    pub usage: &'a TokenUsageLike,
}

/// The runtime a compaction runs in.
pub trait CompactActiveHost<E: CompactPostEntry> {
    /// The provider message type of the summary request.
    type Message: Clone;
    /// The summary request's messages: the selected entries and the compaction prompt as the
    /// last user message (`prepareRuntimeProviderRequest`).
    fn request_messages(
        &self,
        entries_for_summary: &[E],
        compact_prompt: &str,
    ) -> Vec<Self::Message>;
    /// The model of the summary request.
    fn summary_model(&mut self) -> &mut dyn CompactSummaryModel<Self::Message>;
    /// The model's output limit (`optionSpecs.maxOutputTokens.max`), when known.
    fn model_max_output_tokens(&self) -> Option<i64>;
    /// Writes the timeline row (one row per operation, replaced at every status).
    fn persist_timeline(&mut self, payload: &CompactTimelinePayload);
    /// Records one summary request's usage or error (`recordModelUsageFact`).
    fn record_model_usage(&mut self, outcome: Result<&CompactSummaryResult, &CompactRequestError>);
    /// The reminders after the summary: agent listing, approved plan file, read files.
    fn post_compact_reminders(&mut self, preserved_entries: &[E]) -> Vec<E>;
    /// The summary user message entry.
    fn summary_entry(&self, content: &str) -> E;
    /// The saved segment of the kept rounds (`selectPersistedCompactTail`; without a store, the
    /// count of [`count_compact_preserved_runtime_messages`]).
    ///
    /// [`count_compact_preserved_runtime_messages`]:
    /// crate::runtime::helpers::compact_preservation::count_compact_preserved_runtime_messages
    fn persisted_tail(
        &mut self,
        summary_message_id: &str,
        groups_preserved: usize,
        preserved_entries: &[E],
    ) -> PersistedCompactTail;
    /// Persists the summary message, its boundary and the reminder messages.
    fn persist_summary(
        &mut self,
        record: &CompactSummaryRecord<'_, E>,
    ) -> Result<(), CompactFailureError>;
    /// The last message of the conversation (`latestConversationMessageId`).
    fn latest_conversation_message_id(&self) -> Option<String>;
    /// Sets it (to the summary message after a compaction).
    fn set_latest_conversation_message_id(&mut self, id: &str);
    /// `cmp_<uuid>`.
    fn new_operation_id(&mut self) -> String;
    /// A new message id.
    fn new_message_id(&mut self) -> String;
    /// A new part id.
    fn new_part_id(&mut self) -> String;
    /// `compact_<uuid>`.
    fn new_boundary_id(&mut self) -> String;
    /// Epoch milliseconds.
    fn now_ms(&self) -> i64;
}

/// `CompactTimelineContext`: what every timeline payload of one operation repeats.
#[derive(Debug, Clone)]
struct CompactTimelineContext {
    operation_id: String,
    message_id: String,
    part_id: String,
    trigger: CompactTrigger,
    phase: CompactPhase,
    compact_reason: CompactReason,
    source_command_id: Option<String>,
    started_at: i64,
    pre_compact_token_count: i64,
}

/// The update of [`build_compact_timeline_payload`].
#[derive(Debug, Clone, Default)]
struct TimelineUpdate {
    attempt: Option<i64>,
    boundary_id: Option<String>,
    ended_at: Option<i64>,
    max_attempts: Option<i64>,
    post_compact_token_count: Option<i64>,
    reason: Option<String>,
    replace: Option<bool>,
    summary_message_id: Option<String>,
    tail_start_message_id: Option<String>,
    true_post_compact_token_count: Option<i64>,
}

/// `buildCompactTimelinePayload` (compact-persistence.ts).
fn build_compact_timeline_payload(
    timeline: &CompactTimelineContext,
    status: CompactTimelineStatus,
    update: TimelineUpdate,
) -> CompactTimelinePayload {
    CompactTimelinePayload {
        operation_id: timeline.operation_id.clone(),
        message_id: timeline.message_id.clone(),
        part_id: Some(timeline.part_id.clone()),
        status,
        trigger: timeline.trigger,
        phase: Some(timeline.phase),
        compact_reason: Some(timeline.compact_reason),
        display: CompactTimelineDisplay::Separator,
        replace: update.replace,
        reason: update.reason,
        boundary_id: update.boundary_id,
        summary_message_id: update.summary_message_id,
        tail_start_message_id: update.tail_start_message_id,
        source_command_id: timeline.source_command_id.clone(),
        pre_compact_token_count: Some(timeline.pre_compact_token_count),
        post_compact_token_count: update.post_compact_token_count,
        true_post_compact_token_count: update.true_post_compact_token_count,
        attempt: update.attempt,
        max_attempts: update.max_attempts,
        started_at: Some(timeline.started_at),
        ended_at: update.ended_at,
    }
}

/// The selection an attempt works on; reset to the initial one before every retry.
struct SelectionState<E> {
    current: CompactEntrySelection<E>,
    entries_for_summary: Vec<E>,
}

impl<E: CompactPostEntry> SelectionState<E> {
    fn new(selection: &CompactEntrySelection<E>) -> SelectionState<E> {
        SelectionState {
            current: selection.clone(),
            entries_for_summary: selection.entries_for_summary.clone(),
        }
    }
}

/// `compactActiveConversation`.
pub fn compact_active_conversation<E: CompactPostEntry, H: CompactActiveHost<E>>(
    host: &mut H,
    input: &CompactActiveInput<'_, E>,
    cancel: &CancelToken,
) -> Result<CompactActiveResult<E>, CompactActiveError> {
    check_cancel(cancel)?;
    let trigger = input.trigger;
    let phase = input
        .phase
        .unwrap_or_else(|| default_compact_phase_for_trigger(trigger));
    let compact_reason = input
        .compact_reason
        .unwrap_or_else(|| default_compact_reason_for_trigger(trigger));
    let active_entries = input.active_entries;
    let initial_selection = select_initial_compact_entries_for_active_conversation(
        active_entries,
        input.initial_prompt_too_long_cause,
        trigger,
    );
    let mut state = SelectionState::new(&initial_selection);
    let pre_compact_token_count = estimate_runtime_entry_tokens(active_entries);
    let max_attempts = if trigger == CompactTrigger::Auto {
        AUTO_COMPACT_MAX_ATTEMPTS
    } else {
        1
    };
    let attempts = |attempt: i64| (max_attempts > 1).then_some((attempt, max_attempts));
    let mut attempt = 1;
    let timeline = CompactTimelineContext {
        operation_id: host.new_operation_id(),
        message_id: host.new_message_id(),
        part_id: host.new_part_id(),
        trigger,
        phase,
        compact_reason,
        source_command_id: input.source_command_id.clone(),
        started_at: host.now_ms(),
        pre_compact_token_count,
    };

    if !has_enough_runtime_entries_to_compact(&state.entries_for_summary) {
        // Right after a compaction or with too little history `/compact` is a healthy no-op,
        // not a failure; the rapid-refill tracking only counts real boundaries.
        let skipped = build_compact_timeline_payload(
            &timeline,
            CompactTimelineStatus::Skipped,
            TimelineUpdate {
                ended_at: Some(host.now_ms()),
                replace: Some(true),
                ..TimelineUpdate::default()
            },
        );
        host.persist_timeline(&skipped);
        return Ok(CompactActiveResult {
            display_text: COMPACT_SKIPPED_DISPLAY_TEXT,
            entries: active_entries.to_vec(),
            outcome: CompactAttemptOutcome::Skipped,
            token_count: pre_compact_token_count,
            boundary: None,
        });
    }

    let started = build_compact_timeline_payload(
        &timeline,
        CompactTimelineStatus::Started,
        TimelineUpdate {
            attempt: attempts(attempt).map(|(a, _)| a),
            max_attempts: attempts(attempt).map(|(_, m)| m),
            ..TimelineUpdate::default()
        },
    );
    host.persist_timeline(&started);
    // As the original (outside its retry scope): a cancel here leaves the row `started`, which
    // a reopen reads as interrupted.
    check_cancel(cancel)?;

    loop {
        let context = AttemptContext {
            timeline: &timeline,
            pre_compact_token_count,
            attempt,
            max_attempts,
        };
        match run_attempt(host, input, &context, &mut state, cancel) {
            Ok(result) => return Ok(result),
            Err(error) => {
                if trigger == CompactTrigger::Auto
                    && attempt < max_attempts
                    && !matches!(error, CompactActiveError::Cancelled(_))
                    && !cancel.is_cancelled()
                    && is_auto_compact_retryable_error(&error)
                {
                    attempt += 1;
                    // An automatic compaction's failed attempt is no failed row yet: the same
                    // operation shows `retrying` until the last attempt fails.
                    let retrying = build_compact_timeline_payload(
                        &timeline,
                        CompactTimelineStatus::Retrying,
                        TimelineUpdate {
                            attempt: Some(attempt),
                            max_attempts: Some(max_attempts),
                            reason: Some(failure_reason(&error)),
                            ..TimelineUpdate::default()
                        },
                    );
                    host.persist_timeline(&retrying);
                    state = SelectionState::new(&initial_selection);
                    continue;
                }
                finish_failure(host, &timeline, attempt, max_attempts, &error);
                return Err(error);
            }
        }
    }
}

/// What one attempt repeats of its operation.
struct AttemptContext<'a> {
    timeline: &'a CompactTimelineContext,
    pre_compact_token_count: i64,
    attempt: i64,
    max_attempts: i64,
}

fn run_attempt<E: CompactPostEntry, H: CompactActiveHost<E>>(
    host: &mut H,
    input: &CompactActiveInput<'_, E>,
    context: &AttemptContext<'_>,
    state: &mut SelectionState<E>,
    cancel: &CancelToken,
) -> Result<CompactActiveResult<E>, CompactActiveError> {
    let AttemptContext {
        timeline,
        pre_compact_token_count,
        attempt,
        max_attempts,
    } = *context;
    let trigger = input.trigger;
    let last_summarized_message_id = host.latest_conversation_message_id();
    let compact_prompt = build_compact_prompt(input.custom_instructions);
    let mut prompt_too_long_attempts: i64 = 0;
    let max_output_tokens = cap_compact_summary_max_output_tokens(host.model_max_output_tokens());

    let result = loop {
        let request = CompactSummaryModelRequest {
            messages: host.request_messages(&state.entries_for_summary, &compact_prompt),
            max_output_tokens: Some(max_output_tokens),
            call_cause: CompactCallCause::Initial,
        };
        let outcome = run_compact_summary_model_request(host.summary_model(), &request, cancel);
        host.record_model_usage(outcome.as_ref());
        let overflow = match outcome {
            Err(error) => {
                if error.cancelled || cancel.is_cancelled() {
                    return Err(cancelled_error(cancel, &error.message));
                }
                if !is_model_context_exceeded_error(&error) {
                    return Err(CompactActiveError::Failed(request_failure(&error)));
                }
                error.cause.clone()
            }
            Ok(result) => match create_compact_context_exceeded_finish_error(&result) {
                // A summary can also report the overflow by its finish reason; it goes through
                // the same reselection so that path loses no context either.
                Some(error) => PromptTooLongCause::message(&error.message),
                None => break result,
            },
        };
        if reselect_entries_after_prompt_too_long(input, state, &overflow)
            || truncate_entries_after_prompt_too_long(
                trigger,
                state,
                prompt_too_long_attempts,
                &overflow,
            )
        {
            prompt_too_long_attempts += 1;
            continue;
        }
        return Err(CompactActiveError::Failed(CompactFailureError::Core(
            Box::new(create_compact_prompt_too_long_error(
                prompt_too_long_attempts,
                pre_compact_token_count,
            )),
        )));
    };

    let summary = format_compact_summary_or_throw(&result)
        .map_err(|error| CompactActiveError::Failed(CompactFailureError::Core(error)))?;
    check_cancel(cancel)?;
    let preserved_entries = state.current.preserved_entries.clone();
    let post_compact_reminder_entries = host.post_compact_reminders(&preserved_entries);
    let boundary_id = host.new_boundary_id();
    let summary_message_id = host.new_message_id();
    let summary_message_content = build_compact_summary_message(
        &summary,
        &CompactSummaryMessageOptions {
            suppress_followup: true,
            ..CompactSummaryMessageOptions::default()
        },
    );
    let preservation = host.persisted_tail(
        &summary_message_id,
        state.current.groups_preserved,
        &preserved_entries,
    );
    let summary_entry = host.summary_entry(&summary_message_content);
    let post_compact_entries = build_post_compact_runtime_entries(
        input.active_entries,
        &summary_entry,
        &post_compact_reminder_entries,
        &preserved_entries,
    );
    let true_post_compact_token_count = estimate_runtime_entry_tokens(&post_compact_entries);
    let provider_post_compact_token_count = get_usage_total_tokens(Some(&result.usage));
    let entries_to_summarize = get_runtime_entries_to_summarize(&state.entries_for_summary);
    let boundary = build_manual_compact_boundary(&BuildManualCompactBoundaryInput {
        pre_compact_discovered_tools: Some(Vec::new()),
        auto_compact_threshold: input.auto_compact_threshold,
        boundary_id,
        compact_reason: Some(timeline.compact_reason),
        custom_instructions: input.custom_instructions.map(str::to_string),
        kept_message_count: (state.current.groups_preserved > 0)
            .then_some(preservation.kept_message_count),
        last_summarized_message_id: last_summarized_message_id.clone(),
        phase: Some(timeline.phase),
        post_compact_token_count: Some(provider_post_compact_token_count),
        preserved_segment: preservation.preserved_segment,
        pre_compact_token_count,
        summarized_message_count: entries_to_summarize.len() as i64,
        summary_message_id: summary_message_id.clone(),
        trace_context: input.trace_context.clone(),
        trigger: Some(trigger),
        true_post_compact_token_count: Some(true_post_compact_token_count),
        will_retrigger_next_turn: input
            .auto_compact_threshold
            .map(|threshold| true_post_compact_token_count >= threshold),
    });

    // The summary and its boundary are saved first; only then is the history replaced.
    host.persist_summary(&CompactSummaryRecord {
        summary_message_id: &summary_message_id,
        content: &summary_message_content,
        summary: &summary,
        boundary: &boundary,
        operation_id: &timeline.operation_id,
        post_compact_reminder_entries: &post_compact_reminder_entries,
        usage: &result.usage,
    })
    .map_err(CompactActiveError::Failed)?;

    let completed = build_compact_timeline_payload(
        timeline,
        CompactTimelineStatus::Completed,
        TimelineUpdate {
            attempt: (max_attempts > 1).then_some(attempt),
            max_attempts: (max_attempts > 1).then_some(max_attempts),
            boundary_id: Some(boundary.boundary_id.clone()),
            ended_at: Some(host.now_ms()),
            post_compact_token_count: Some(provider_post_compact_token_count),
            replace: Some(true),
            summary_message_id: Some(summary_message_id.clone()),
            tail_start_message_id: last_summarized_message_id,
            true_post_compact_token_count: Some(true_post_compact_token_count),
            ..TimelineUpdate::default()
        },
    );
    host.persist_timeline(&completed);
    host.set_latest_conversation_message_id(&summary_message_id);

    Ok(CompactActiveResult {
        display_text: COMPACTED_DISPLAY_TEXT,
        entries: post_compact_entries,
        outcome: CompactAttemptOutcome::Compacted,
        token_count: provider_post_compact_token_count,
        boundary: Some(boundary),
    })
}

fn reselect_entries_after_prompt_too_long<E: CompactPostEntry>(
    input: &CompactActiveInput<'_, E>,
    state: &mut SelectionState<E>,
    cause: &PromptTooLongCause,
) -> bool {
    let Some(reselected) = select_compact_entries_after_prompt_too_long(
        input.active_entries,
        cause,
        input.trigger,
        state.current.groups_preserved,
    ) else {
        return false;
    };
    state.entries_for_summary = reselected.entries_for_summary.clone();
    state.current = reselected;
    true
}

fn truncate_entries_after_prompt_too_long<E: CompactPostEntry>(
    trigger: CompactTrigger,
    state: &mut SelectionState<E>,
    prompt_too_long_attempts: i64,
    cause: &PromptTooLongCause,
) -> bool {
    if !can_use_compact_summary_truncation_fallback(trigger) {
        return false;
    }
    let Some(truncated) = truncate_compact_summary_request_entries_after_prompt_too_long(
        prompt_too_long_attempts,
        cause,
        &state.entries_for_summary,
    ) else {
        return false;
    };
    state.entries_for_summary = truncated;
    true
}

fn finish_failure<E: CompactPostEntry, H: CompactActiveHost<E>>(
    host: &mut H,
    timeline: &CompactTimelineContext,
    attempt: i64,
    max_attempts: i64,
    error: &CompactActiveError,
) {
    let status = if matches!(error, CompactActiveError::Cancelled(_)) {
        CompactTimelineStatus::Interrupted
    } else {
        CompactTimelineStatus::Failed
    };
    let payload = build_compact_timeline_payload(
        timeline,
        status,
        TimelineUpdate {
            attempt: Some(attempt),
            ended_at: Some(host.now_ms()),
            max_attempts: (max_attempts > 1).then_some(max_attempts),
            reason: Some(failure_reason(error)),
            replace: Some(true),
            ..TimelineUpdate::default()
        },
    );
    host.persist_timeline(&payload);
}

fn failure_reason(error: &CompactActiveError) -> String {
    match error {
        CompactActiveError::Cancelled(reason) => reason.clone(),
        CompactActiveError::Failed(error) => compact_failure_reason_from_error(error),
    }
}

fn check_cancel(cancel: &CancelToken) -> Result<(), CompactActiveError> {
    if cancel.is_cancelled() {
        return Err(cancelled_error(cancel, ""));
    }
    Ok(())
}

fn cancelled_error(cancel: &CancelToken, message: &str) -> CompactActiveError {
    let reason = cancel
        .reason()
        .map(|reason| reason.to_string())
        .filter(|reason| !reason.is_empty())
        .unwrap_or_else(|| message.to_string());
    CompactActiveError::Cancelled(reason)
}

/// A request error as the compaction reports it: a core error keeps its type and `retryable`.
fn request_failure(error: &CompactRequestError) -> CompactFailureError {
    match error.core_type {
        Some(type_) => CompactFailureError::Core(Box::new(CoreError {
            retryable: error.retryable.unwrap_or(false),
            ..create_core_error(
                type_,
                &error.message,
                Some(CreateCoreErrorOptions::default()),
            )
        })),
        None => CompactFailureError::Other(error.message.clone()),
    }
}

/// `isAutoCompactRetryableError`: a core error by its flag, any other error yes.
fn is_auto_compact_retryable_error(error: &CompactActiveError) -> bool {
    match error {
        CompactActiveError::Cancelled(_) => false,
        CompactActiveError::Failed(CompactFailureError::Core(error)) => error.retryable,
        CompactActiveError::Failed(CompactFailureError::Other(_)) => true,
    }
}

/// `canUseCompactSummaryTruncationFallback`: only a manual (or partial) compaction drops rounds.
fn can_use_compact_summary_truncation_fallback(trigger: CompactTrigger) -> bool {
    trigger != CompactTrigger::Auto && trigger != CompactTrigger::Reactive
}

fn select_initial_compact_entries_for_active_conversation<E: CompactPostEntry>(
    active_entries: &[E],
    initial_prompt_too_long_cause: Option<&PromptTooLongCause>,
    trigger: CompactTrigger,
) -> CompactEntrySelection<E> {
    let base_selection = select_compact_entries(active_entries, None, trigger);
    let Some(cause) = initial_prompt_too_long_cause else {
        return base_selection;
    };
    select_compact_entries_for_initial_prompt_too_long(active_entries, cause, trigger)
        .unwrap_or(base_selection)
}

/// `capCompactSummaryMaxOutputTokens`: the normal request's limit (the model's, else 32,000),
/// at most 20,000, at most the model's.
pub fn cap_compact_summary_max_output_tokens(model_max_output_tokens: Option<i64>) -> i64 {
    let desired = model_max_output_tokens
        .unwrap_or(32_000)
        .min(MAX_OUTPUT_TOKENS_FOR_SUMMARY);
    model_max_output_tokens.map_or(desired, |max| desired.min(max))
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::runtime::helpers::compact_selection::tests::{Entry, entry, probe_entries, show};
    use crate::runtime::methods::compact_summary_model_request::CompactStreamFailure;
    use zc_contracts::model::index::model_message_content_to_text;

    type Answer = Result<CompactSummaryResult, CompactRequestError>;

    /// A scripted model: one answer per call, streamed and fallback alike.
    struct Model {
        answers: VecDeque<Answer>,
        requests: Vec<(CompactCallCause, Vec<String>)>,
    }

    impl CompactSummaryModel<String> for Model {
        fn stream_text(
            &mut self,
            request: &CompactSummaryModelRequest<String>,
            _cancel: &CancelToken,
        ) -> Result<CompactSummaryResult, CompactStreamFailure> {
            self.requests
                .push((request.call_cause, request.messages.clone()));
            let answer = self.answers.pop_front().expect("a scripted answer");
            answer.map_err(|error| CompactStreamFailure {
                error,
                committed_content_block: false,
            })
        }
        fn generate_text(
            &mut self,
            request: &CompactSummaryModelRequest<String>,
            _cancel: &CancelToken,
        ) -> Answer {
            self.requests
                .push((request.call_cause, request.messages.clone()));
            self.answers.pop_front().expect("a scripted answer")
        }
    }

    struct Host {
        model: Model,
        timeline: Vec<CompactTimelinePayload>,
        usage: usize,
        persisted: Vec<(String, CompactBoundaryPayload, usize)>,
        latest: Option<String>,
        ids: u32,
    }

    impl Host {
        fn new(answers: Vec<Answer>) -> Host {
            Host {
                model: Model {
                    answers: answers.into(),
                    requests: Vec::new(),
                },
                timeline: Vec::new(),
                usage: 0,
                persisted: Vec::new(),
                latest: Some("msg_last".to_string()),
                ids: 0,
            }
        }
        fn id(&mut self, prefix: &str) -> String {
            self.ids += 1;
            format!("{prefix}_{}", self.ids)
        }
        fn statuses(&self) -> Vec<String> {
            self.timeline
                .iter()
                .map(|p| {
                    let attempt = p
                        .attempt
                        .map(|a| format!(" {a}/{}", p.max_attempts.unwrap_or(0)));
                    let reason = p.reason.as_deref().map(|r| format!(" ({r})"));
                    format!(
                        "{}{}{}",
                        p.status.as_str(),
                        attempt.unwrap_or_default(),
                        reason.unwrap_or_default()
                    )
                })
                .collect()
        }
    }

    impl CompactActiveHost<Entry> for Host {
        type Message = String;
        fn request_messages(&self, entries: &[Entry], prompt: &str) -> Vec<String> {
            let mut out: Vec<String> = entries
                .iter()
                .map(|e| model_message_content_to_text(&e.message.content))
                .collect();
            out.push(prompt.to_string());
            out
        }
        fn summary_model(&mut self) -> &mut dyn CompactSummaryModel<String> {
            &mut self.model
        }
        fn model_max_output_tokens(&self) -> Option<i64> {
            None
        }
        fn persist_timeline(&mut self, payload: &CompactTimelinePayload) {
            self.timeline.push(payload.clone());
        }
        fn record_model_usage(
            &mut self,
            _outcome: Result<&CompactSummaryResult, &CompactRequestError>,
        ) {
            self.usage += 1;
        }
        fn post_compact_reminders(&mut self, _preserved: &[Entry]) -> Vec<Entry> {
            vec![Entry {
                attachment: true,
                ..entry("user", "REMIND")
            }]
        }
        fn summary_entry(&self, content: &str) -> Entry {
            entry("user", content)
        }
        fn persisted_tail(
            &mut self,
            _summary: &str,
            groups: usize,
            preserved: &[Entry],
        ) -> PersistedCompactTail {
            PersistedCompactTail {
                preserved_segment: None,
                kept_message_count: if groups > 0 {
                    preserved.len() as i64
                } else {
                    0
                },
            }
        }
        fn persist_summary(
            &mut self,
            record: &CompactSummaryRecord<'_, Entry>,
        ) -> Result<(), CompactFailureError> {
            self.persisted.push((
                record.content.to_string(),
                record.boundary.clone(),
                record.post_compact_reminder_entries.len(),
            ));
            Ok(())
        }
        fn latest_conversation_message_id(&self) -> Option<String> {
            self.latest.clone()
        }
        fn set_latest_conversation_message_id(&mut self, id: &str) {
            self.latest = Some(id.to_string());
        }
        fn new_operation_id(&mut self) -> String {
            self.id("cmp")
        }
        fn new_message_id(&mut self) -> String {
            self.id("msg")
        }
        fn new_part_id(&mut self) -> String {
            self.id("part")
        }
        fn new_boundary_id(&mut self) -> String {
            self.id("compact")
        }
        fn now_ms(&self) -> i64 {
            1_000
        }
    }

    fn answer(text: &str, total: i64) -> Answer {
        Ok(CompactSummaryResult {
            text: text.to_string(),
            finish_reason: "stop".to_string(),
            usage: TokenUsageLike {
                total_tokens: Some(total),
                ..TokenUsageLike::default()
            },
            ..CompactSummaryResult::default()
        })
    }

    fn down() -> Answer {
        Err(CompactRequestError::plain("summary endpoint down"))
    }

    fn overflow() -> Answer {
        Err(CompactRequestError::plain(
            "request (210000 tokens) exceeds the available context size (204800 tokens), try increasing it",
        ))
    }

    fn input<'a>(
        entries: &'a [Entry],
        trigger: CompactTrigger,
        trace: &'a TraceContext,
    ) -> CompactActiveInput<'a, Entry> {
        CompactActiveInput {
            custom_instructions: None,
            active_entries: entries,
            trigger,
            phase: None,
            compact_reason: None,
            auto_compact_threshold: None,
            initial_prompt_too_long_cause: None,
            source_command_id: None,
            trace_context: trace,
        }
    }

    fn trace() -> TraceContext {
        TraceContext {
            trace_id: "trace_t".to_string(),
            query_id: None,
            span_id: None,
            parent_span_id: None,
            parent_id: None,
            session_id: None,
            turn_id: Some("turn_t".to_string()),
            attributes: None,
        }
    }

    const SUMMARY: &str = "<analysis>a</analysis><summary>Read a.txt.</summary>";

    /// A manual compaction (probe A3's shape): every round summarized, nothing kept, one
    /// attempt, the history = prefix + summary + reminders, answer "Compacted".
    #[test]
    fn a_manual_compaction_summarizes_every_round() {
        let entries = probe_entries();
        let trace = trace();
        let mut host = Host::new(vec![answer(SUMMARY, 940)]);
        let result = compact_active_conversation(
            &mut host,
            &input(&entries, CompactTrigger::Manual, &trace),
            &CancelToken::new(),
        )
        .expect("the compaction runs");
        assert_eq!(result.display_text, "Compacted");
        assert_eq!(result.token_count, 940);
        assert_eq!(show(&result.entries), "s:sys u:<syst u:This  x:REMIN");
        assert_eq!(host.statuses(), ["started", "completed"]);
        let boundary = result.boundary.expect("a boundary");
        assert_eq!(
            (
                boundary.summarized_message_count,
                boundary.kept_message_count
            ),
            (9, Some(0))
        );
        assert_eq!(boundary.phase.map(|p| p.as_str()), Some("standalone_turn"));
        assert_eq!(
            boundary.compact_reason.map(|r| r.as_str()),
            Some("user_requested")
        );
        assert_eq!(boundary.post_compact_token_count, Some(940));
        assert_eq!(
            boundary.last_summarized_message_id.as_deref(),
            Some("msg_last")
        );
        let (cause, messages) = &host.model.requests[0];
        assert_eq!((*cause, messages.len()), (CompactCallCause::Initial, 12));
        assert!(messages[11].starts_with("CRITICAL: Respond with TEXT ONLY."));
        assert_eq!(host.persisted.len(), 1);
        assert!(
            host.persisted[0]
                .0
                .contains("\n\nSummary:\nRead a.txt.\nContinue the conversation")
        );
        assert_eq!(
            host.latest.as_deref(),
            Some(boundary.summary_message_ids[0].as_str())
        );
        let completed = host.timeline.last().expect("rows");
        assert_eq!(completed.tail_start_message_id.as_deref(), Some("msg_last"));
        assert_eq!(completed.replace, Some(true));
    }

    /// An automatic compaction keeps the last round and reports attempts n/3.
    #[test]
    fn an_automatic_compaction_keeps_the_last_round() {
        let entries = probe_entries();
        let trace = trace();
        let mut host = Host::new(vec![answer(SUMMARY, 50)]);
        let mut auto = input(&entries, CompactTrigger::Auto, &trace);
        auto.auto_compact_threshold = Some(10);
        let result =
            compact_active_conversation(&mut host, &auto, &CancelToken::new()).expect("runs");
        assert_eq!(
            show(&result.entries),
            "s:sys u:<syst u:This  a:a3... u:q4... x:REMIN"
        );
        assert_eq!(host.statuses(), ["started 1/3", "completed 1/3"]);
        let boundary = result.boundary.expect("a boundary");
        assert_eq!(boundary.kept_message_count, Some(2));
        assert_eq!(boundary.will_retrigger_next_turn, Some(true));
        assert_eq!(boundary.phase.map(|p| p.as_str()), Some("pre_request"));
    }

    /// Probe B4: three attempts of stream + fallback, `retrying` 2/3 and 3/3, then `failed`.
    #[test]
    fn an_automatic_compaction_fails_after_three_attempts() {
        let entries = probe_entries();
        let trace = trace();
        let mut host = Host::new((0..6).map(|_| down()).collect());
        let error = compact_active_conversation(
            &mut host,
            &input(&entries, CompactTrigger::Auto, &trace),
            &CancelToken::new(),
        )
        .expect_err("the endpoint is down");
        assert_eq!(error.message(), "summary endpoint down");
        assert_eq!(host.model.requests.len(), 6);
        assert_eq!(
            host.statuses(),
            [
                "started 1/3",
                "retrying 2/3 (summary endpoint down)",
                "retrying 3/3 (summary endpoint down)",
                "failed 3/3 (summary endpoint down)"
            ]
        );
        assert_eq!(host.usage, 3);
    }

    /// Probe D1 and D3-D5: skip, a model error, a tool call, an empty summary (manual: one
    /// attempt each).
    #[test]
    fn manual_failures_and_the_skip() {
        let entries = probe_entries();
        let trace = trace();
        let mut host = Host::new(Vec::new());
        let skipped = compact_active_conversation(
            &mut host,
            &input(&entries[..3], CompactTrigger::Manual, &trace),
            &CancelToken::new(),
        )
        .expect("a skip is no error");
        assert_eq!(
            (skipped.display_text, skipped.outcome),
            (COMPACT_SKIPPED_DISPLAY_TEXT, CompactAttemptOutcome::Skipped)
        );
        assert_eq!(host.statuses(), ["skipped"]);

        let tool = Ok(CompactSummaryResult {
            tool_call_names: vec!["Read".to_string()],
            ..answer(SUMMARY, 1).expect("an answer")
        });
        let cases = [
            (
                vec![down(), down()],
                "summary endpoint down",
                "failed 1/0 (summary endpoint down)",
                2,
            ),
            (
                vec![tool],
                "Tool use is not allowed during compaction",
                "failed 1/0 (model_error)",
                1,
            ),
            (
                vec![answer("<analysis>only</analysis>", 1)],
                "Failed to generate compact summary",
                "failed 1/0 (model_error)",
                1,
            ),
        ];
        for (answers, message, row, requests) in cases {
            let mut host = Host::new(answers);
            let error = compact_active_conversation(
                &mut host,
                &input(&entries, CompactTrigger::Manual, &trace),
                &CancelToken::new(),
            )
            .expect_err("fails");
            assert_eq!(error.message(), message);
            assert_eq!(host.statuses().last().map(String::as_str), Some(row));
            assert_eq!(host.model.requests.len(), requests, "{message}");
            assert!(host.persisted.is_empty());
        }
    }

    /// The summary request overflows: a manual compaction drops the oldest rounds behind the
    /// marker; an automatic one keeps one more round out of the summary.
    #[test]
    fn overflow_of_the_summary_request_retries_with_less() {
        let entries = probe_entries();
        let trace = trace();
        let mut host = Host::new(vec![overflow(), answer(SUMMARY, 5)]);
        compact_active_conversation(
            &mut host,
            &input(&entries, CompactTrigger::Manual, &trace),
            &CancelToken::new(),
        )
        .expect("the retry fits");
        assert_eq!(
            host.model.requests[1].1[2],
            "[earlier conversation truncated for compaction retry]"
        );

        let mut host = Host::new(vec![overflow(), answer(SUMMARY, 5)]);
        let result = compact_active_conversation(
            &mut host,
            &input(&entries, CompactTrigger::Auto, &trace),
            &CancelToken::new(),
        )
        .expect("the retry fits");
        assert_eq!(host.model.requests[1].1.len(), 8);
        assert_eq!(result.boundary.and_then(|b| b.kept_message_count), Some(4));

        let mut host = Host::new((0..4).map(|_| overflow()).collect());
        let error = compact_active_conversation(
            &mut host,
            &input(&entries, CompactTrigger::Manual, &trace),
            &CancelToken::new(),
        )
        .expect_err("stays too long");
        assert_eq!(
            error.message(),
            "Conversation too long to compact automatically. Try /compact again after narrowing the active context."
        );
        assert_eq!(host.model.requests.len(), 4);
    }

    /// Probe D6: a cancel before the start writes no row; a cancel during the request writes
    /// `interrupted` with the reason.
    #[test]
    fn a_cancel_interrupts() {
        let entries = probe_entries();
        let trace = trace();
        let cancel = CancelToken::new();
        cancel.cancel(zc_rt::CancelReason::Other("user escape".to_string()));
        let mut host = Host::new(Vec::new());
        let error = compact_active_conversation(
            &mut host,
            &input(&entries, CompactTrigger::Manual, &trace),
            &cancel,
        )
        .expect_err("cancelled");
        assert!(matches!(error, CompactActiveError::Cancelled(_)));
        assert!(host.timeline.is_empty());

        let mut host = Host::new(vec![Err(CompactRequestError {
            cancelled: true,
            ..CompactRequestError::plain("user escape")
        })]);
        let error = compact_active_conversation(
            &mut host,
            &input(&entries, CompactTrigger::Manual, &trace),
            &CancelToken::new(),
        )
        .expect_err("cancelled");
        assert_eq!(error.message(), "user escape");
        assert_eq!(
            host.statuses(),
            ["started", "interrupted 1/0 (user escape)"]
        );
    }

    #[test]
    fn the_summary_output_limit() {
        assert_eq!(cap_compact_summary_max_output_tokens(None), 20_000);
        assert_eq!(cap_compact_summary_max_output_tokens(Some(4_096)), 4_096);
        assert_eq!(
            cap_compact_summary_max_output_tokens(Some(1_000_000)),
            20_000
        );
    }
}
