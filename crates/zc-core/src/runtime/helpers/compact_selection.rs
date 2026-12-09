//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/compact-selection.ts`: which part of
//! the history a compaction summarizes and which recent rounds it keeps verbatim, and the
//! retries when the summary request itself is too long (keep more recent rounds for automatic
//! and reactive compaction, drop the oldest rounds for a manual one).
//!
//! Differences:
//! - The runtime's message history (`RuntimeMessageEntry`, agent/message-history.ts) is not
//!   ported. The functions are generic over [`CompactRuntimeEntry`]: what they read of an entry
//!   (its role, whether it belongs to the context prefix, its provider messages for the token
//!   estimate) and how a plain user entry is made (the retry marker).
//! - The error a too-long request failed with (`unknown`, walked through `message`,
//!   `errorDetails`, `details`, `body`, then `cause`, `lastError`, `error`, at most 7 levels) is
//!   [`PromptTooLongCause`]: those texts in the order the walk visits them.
//! - The logger of the truncation retry is not ported (no logging in the port's screen).

use std::sync::OnceLock;

use zc_contracts::compact::index::CompactTrigger;
use zc_contracts::model::index::model_message_content_to_text;
use zc_regex::JsRegex;

use crate::compact::manual::{
    COMPACT_PROMPT_TOO_LONG_RETRY_MARKER, CompactModelMessage, MAX_COMPACT_PROMPT_TOO_LONG_RETRIES,
    estimate_message_tokens,
};
use crate::compact::rounds::group_by_assistant_started_rounds;

/// What compaction reads of one runtime history entry.
pub trait CompactRuntimeEntry: Clone {
    /// `runtimeEntryRole`: `system`, `user` (attachments too), `assistant` or `tool`.
    fn compact_role(&self) -> &str;
    /// `isRuntimeContextPrefixEntry`: the system prompt and the context-prefix and skills
    /// listing messages (by metadata, else a user message starting with `<system-reminder>`).
    fn is_context_prefix(&self) -> bool;
    /// `isRuntimeAttachmentEntry`.
    fn is_attachment(&self) -> bool;
    /// The provider messages the entry becomes (`buildProviderRequestMessages`), which the
    /// token estimate measures.
    fn provider_messages(&self) -> Vec<CompactModelMessage>;
    /// `{ message: { role: "user", content } }`: a plain user message.
    fn plain_user(content: &str) -> Self;
    /// An attachment's metadata source (`None` for a message).
    fn attachment_source(&self) -> Option<&str> {
        None
    }
    /// A message that belongs to one query only (`entry.queryScope`).
    fn is_query_scoped(&self) -> bool {
        false
    }
}

/// The error texts of a too-long request, in the order the original's walk reads them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptTooLongCause {
    /// `message`, `errorDetails`, `details`, `body` of each level, outermost first.
    pub texts: Vec<String>,
}

impl PromptTooLongCause {
    /// A cause of one text (an error message).
    pub fn message(text: &str) -> PromptTooLongCause {
        PromptTooLongCause {
            texts: vec![text.to_string()],
        }
    }
}

/// `CompactEntrySelection`.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactEntrySelection<E> {
    /// The context prefix and the rounds the summary covers.
    pub entries_for_summary: Vec<E>,
    /// How many recent rounds are kept verbatim.
    pub groups_preserved: usize,
    /// Those rounds.
    pub preserved_entries: Vec<E>,
    /// The rounds after the prefix.
    pub total_groups: usize,
}

/// `selectCompactEntries`: a manual compaction summarizes every round; automatic and reactive
/// compaction keep the last round (and at least `minimum_groups_to_preserve`, never all).
pub fn select_compact_entries<E: CompactRuntimeEntry>(
    entries: &[E],
    minimum_groups_to_preserve: Option<usize>,
    trigger: CompactTrigger,
) -> CompactEntrySelection<E> {
    let split = split_runtime_entries_for_compact_selection(entries, trigger);
    let base_groups_to_preserve =
        usize::from(split.should_preserve_recent && split.groups.len() > 1);
    let requested_groups_to_preserve =
        base_groups_to_preserve.max(minimum_groups_to_preserve.unwrap_or(0));
    let max_groups_to_preserve = split.groups.len().saturating_sub(1);
    let groups_to_preserve = if split.should_preserve_recent {
        requested_groups_to_preserve.min(max_groups_to_preserve)
    } else {
        0
    };
    let summary_count = split.groups.len() - groups_to_preserve;

    let mut entries_for_summary = split.prefix_entries;
    entries_for_summary.extend(split.groups[..summary_count].iter().flatten().cloned());
    CompactEntrySelection {
        entries_for_summary,
        groups_preserved: groups_to_preserve,
        preserved_entries: split.groups[summary_count..]
            .iter()
            .flatten()
            .cloned()
            .collect(),
        total_groups: split.groups.len(),
    }
}

/// `selectCompactEntriesAfterPromptTooLong`: keep more recent rounds out of the summary (as
/// many as cover the reported token gap, else one more); `None` when nothing more can move.
pub fn select_compact_entries_after_prompt_too_long<E: CompactRuntimeEntry>(
    entries: &[E],
    prompt_too_long_cause: &PromptTooLongCause,
    trigger: CompactTrigger,
    current_groups_preserved: usize,
) -> Option<CompactEntrySelection<E>> {
    infallible(select_compact_entries_after_prompt_too_long_core(
        entries,
        prompt_too_long_cause,
        trigger,
        current_groups_preserved,
        &screen_estimate::<E>,
    ))
}

/// The token estimate a selection core measures with: the screen's per-entry estimate, or the
/// runtime's projection of the whole list (`on_runtime`), which can fail as the original throws.
type EntryTokenEstimate<'a, E, X> = &'a dyn Fn(&[E]) -> Result<i64, X>;

fn screen_estimate<E: CompactRuntimeEntry>(entries: &[E]) -> Result<i64, std::convert::Infallible> {
    Ok(estimate_runtime_entry_tokens(entries))
}

fn infallible<T>(result: Result<T, std::convert::Infallible>) -> T {
    match result {
        Ok(value) => value,
        Err(never) => match never {},
    }
}

fn select_compact_entries_after_prompt_too_long_core<E: CompactRuntimeEntry, X>(
    entries: &[E],
    prompt_too_long_cause: &PromptTooLongCause,
    trigger: CompactTrigger,
    current_groups_preserved: usize,
    estimate: EntryTokenEstimate<'_, E, X>,
) -> Result<Option<CompactEntrySelection<E>>, X> {
    let split = split_runtime_entries_for_compact_selection(entries, trigger);
    if !split.should_preserve_recent || split.groups.len() < 2 {
        return Ok(None);
    }

    let max_groups_to_preserve = split.groups.len() - 1;
    if current_groups_preserved >= max_groups_to_preserve {
        return Ok(None);
    }

    let summarized_group_count = split.groups.len() - current_groups_preserved;
    let groups_for_summary = &split.groups[..summarized_group_count];
    if groups_for_summary.len() < 2 {
        return Ok(None);
    }

    let groups_to_move = count_recent_groups_to_preserve_after_prompt_too_long(
        groups_for_summary,
        prompt_too_long_cause,
        estimate,
    )?;
    let next_groups_preserved =
        max_groups_to_preserve.min(current_groups_preserved + groups_to_move);
    if next_groups_preserved <= current_groups_preserved {
        return Ok(None);
    }

    let next_selection = select_compact_entries(entries, Some(next_groups_preserved), trigger);
    Ok(
        has_enough_runtime_entries_to_compact(&next_selection.entries_for_summary)
            .then_some(next_selection),
    )
}

/// `selectCompactEntriesForInitialPromptTooLong`: the first selection of a reactive compaction
/// whose model request reported how far it overflowed: keep as many recent rounds as cover the
/// gap beyond the last round. `None` without a gap or with three rounds or fewer.
pub fn select_compact_entries_for_initial_prompt_too_long<E: CompactRuntimeEntry>(
    entries: &[E],
    prompt_too_long_cause: &PromptTooLongCause,
    trigger: CompactTrigger,
) -> Option<CompactEntrySelection<E>> {
    infallible(select_compact_entries_for_initial_prompt_too_long_core(
        entries,
        prompt_too_long_cause,
        trigger,
        &screen_estimate::<E>,
    ))
}

fn select_compact_entries_for_initial_prompt_too_long_core<E: CompactRuntimeEntry, X>(
    entries: &[E],
    prompt_too_long_cause: &PromptTooLongCause,
    trigger: CompactTrigger,
    estimate: EntryTokenEstimate<'_, E, X>,
) -> Result<Option<CompactEntrySelection<E>>, X> {
    let split = split_runtime_entries_for_compact_selection(entries, trigger);
    if !split.should_preserve_recent || split.groups.len() <= 3 {
        return Ok(None);
    }

    let Some(token_gap) = get_prompt_too_long_token_gap(prompt_too_long_cause) else {
        return Ok(None);
    };
    let group_token_estimates = estimate_compact_group_tokens(&split.groups, estimate)?;
    let already_preserved_tokens = group_token_estimates.last().copied().unwrap_or(0);
    let remaining_token_gap = token_gap - already_preserved_tokens;
    if remaining_token_gap <= 0 {
        return Ok(None);
    }

    let additional_groups_to_preserve = count_recent_groups_to_cover_token_gap(
        &group_token_estimates,
        split.groups.len() - 1,
        remaining_token_gap,
    );
    let next_selection =
        select_compact_entries(entries, Some(1 + additional_groups_to_preserve), trigger);
    Ok(
        has_enough_runtime_entries_to_compact(&next_selection.entries_for_summary)
            .then_some(next_selection),
    )
}

/// `getRuntimeEntriesToSummarize`: every entry outside the context prefix.
pub fn get_runtime_entries_to_summarize<E: CompactRuntimeEntry>(entries: &[E]) -> Vec<E> {
    entries
        .iter()
        .filter(|entry| !entry.is_context_prefix())
        .cloned()
        .collect()
}

/// `hasEnoughRuntimeEntriesToCompact`: two rounds and one assistant message outside the prefix.
pub fn has_enough_runtime_entries_to_compact<E: CompactRuntimeEntry>(entries: &[E]) -> bool {
    let entries_to_summarize = get_runtime_entries_to_summarize(entries);
    group_runtime_entries_by_compact_round(&entries_to_summarize).len() >= 2
        && entries_to_summarize
            .iter()
            .any(|entry| entry.compact_role() == "assistant")
}

/// `estimateRuntimeEntryTokens`: the estimate of the entries' provider messages.
pub fn estimate_runtime_entry_tokens<E: CompactRuntimeEntry>(entries: &[E]) -> i64 {
    let messages: Vec<CompactModelMessage> = entries
        .iter()
        .flat_map(CompactRuntimeEntry::provider_messages)
        .collect();
    estimate_message_tokens(&messages)
}

/// `truncateCompactSummaryRequestEntriesAfterPromptTooLong`: a manual compaction's retry after
/// its summary request was too long: the oldest rounds dropped (as many as cover the gap,
/// else a fifth, at least one, never all) behind the retry marker when the rest starts with an
/// assistant message. `None` after [`MAX_COMPACT_PROMPT_TOO_LONG_RETRIES`] retries or when
/// nothing can be dropped.
pub fn truncate_compact_summary_request_entries_after_prompt_too_long<E: CompactRuntimeEntry>(
    attempt: i64,
    cause: &PromptTooLongCause,
    entries_for_summary: &[E],
) -> Option<Vec<E>> {
    infallible(
        truncate_compact_summary_request_entries_after_prompt_too_long_core(
            attempt,
            cause,
            entries_for_summary,
            &screen_estimate::<E>,
        ),
    )
}

fn truncate_compact_summary_request_entries_after_prompt_too_long_core<
    E: CompactRuntimeEntry,
    X,
>(
    attempt: i64,
    cause: &PromptTooLongCause,
    entries_for_summary: &[E],
    estimate: EntryTokenEstimate<'_, E, X>,
) -> Result<Option<Vec<E>>, X> {
    if attempt >= MAX_COMPACT_PROMPT_TOO_LONG_RETRIES {
        return Ok(None);
    }
    truncate_runtime_entries_for_compact_retry(entries_for_summary, cause, estimate)
}

struct CompactSplit<E> {
    groups: Vec<Vec<E>>,
    prefix_entries: Vec<E>,
    should_preserve_recent: bool,
}

fn split_runtime_entries_for_compact_selection<E: CompactRuntimeEntry>(
    entries: &[E],
    trigger: CompactTrigger,
) -> CompactSplit<E> {
    let prefix_count = count_context_prefix_messages(entries);
    CompactSplit {
        groups: group_runtime_entries_by_compact_round(&entries[prefix_count..]),
        prefix_entries: entries[..prefix_count].to_vec(),
        should_preserve_recent: matches!(trigger, CompactTrigger::Auto | CompactTrigger::Reactive),
    }
}

/// `countContextPrefixMessages` (agent/message-history.ts): the leading prefix entries.
pub fn count_context_prefix_messages<E: CompactRuntimeEntry>(entries: &[E]) -> usize {
    entries
        .iter()
        .take_while(|entry| entry.is_context_prefix())
        .count()
}

fn count_recent_groups_to_preserve_after_prompt_too_long<E: CompactRuntimeEntry, X>(
    groups_for_summary: &[Vec<E>],
    prompt_too_long_cause: &PromptTooLongCause,
    estimate: EntryTokenEstimate<'_, E, X>,
) -> Result<usize, X> {
    let Some(token_gap) = get_prompt_too_long_token_gap(prompt_too_long_cause) else {
        return Ok(1);
    };
    let group_token_estimates = estimate_compact_group_tokens(groups_for_summary, estimate)?;
    Ok(count_recent_groups_to_cover_token_gap(
        &group_token_estimates,
        groups_for_summary.len(),
        token_gap,
    ))
}

fn count_recent_groups_to_cover_token_gap(
    group_token_estimates: &[i64],
    group_count: usize,
    token_gap: i64,
) -> usize {
    if token_gap <= 0 || group_count == 0 {
        return 0;
    }

    let mut tokens_covered = 0;
    let mut groups_covered = 0;
    for index in (0..group_count).rev() {
        tokens_covered += group_token_estimates.get(index).copied().unwrap_or(0);
        groups_covered += 1;
        if tokens_covered >= token_gap {
            break;
        }
    }

    if groups_covered + 1 >= group_count {
        return (group_count / 2).max(1);
    }
    groups_covered.max(1)
}

fn estimate_compact_group_tokens<E: CompactRuntimeEntry, X>(
    groups: &[Vec<E>],
    estimate: EntryTokenEstimate<'_, E, X>,
) -> Result<Vec<i64>, X> {
    groups.iter().map(|group| estimate(group)).collect()
}

fn truncate_runtime_entries_for_compact_retry<E: CompactRuntimeEntry, X>(
    entries: &[E],
    prompt_too_long_cause: &PromptTooLongCause,
    estimate: EntryTokenEstimate<'_, E, X>,
) -> Result<Option<Vec<E>>, X> {
    let prefix_count = entries
        .iter()
        .take_while(|entry| entry.is_context_prefix())
        .count();
    let mut candidates = &entries[prefix_count..];
    if candidates
        .first()
        .is_some_and(is_compact_prompt_too_long_retry_marker)
    {
        candidates = &candidates[1..];
    }

    let groups = group_runtime_entries_by_compact_round(candidates);
    if groups.len() < 2 {
        return Ok(None);
    }

    let mut drop_count = 0;
    if let Some(token_gap) = get_prompt_too_long_token_gap(prompt_too_long_cause) {
        let mut dropped_tokens = 0;
        for group in &groups {
            dropped_tokens += estimate(group)?;
            drop_count += 1;
            if dropped_tokens >= token_gap {
                break;
            }
        }
    } else {
        drop_count = (groups.len() / 5).max(1);
    }

    drop_count = drop_count.min(groups.len() - 1);
    if drop_count < 1 {
        return Ok(None);
    }

    let sliced: Vec<E> = groups[drop_count..].iter().flatten().cloned().collect();
    let Some(first) = sliced.first() else {
        return Ok(None);
    };
    let needs_marker = first.compact_role() == "assistant";
    let mut out = entries[..prefix_count].to_vec();
    if needs_marker {
        out.push(E::plain_user(COMPACT_PROMPT_TOO_LONG_RETRY_MARKER));
    }
    out.extend(sliced);
    Ok(Some(out))
}

fn is_compact_prompt_too_long_retry_marker<E: CompactRuntimeEntry>(entry: &E) -> bool {
    if entry.is_attachment() || entry.compact_role() != "user" {
        return false;
    }
    entry.provider_messages().first().is_some_and(|message| {
        model_message_content_to_text(&message.content) == COMPACT_PROMPT_TOO_LONG_RETRY_MARKER
    })
}

fn group_runtime_entries_by_compact_round<E: CompactRuntimeEntry>(entries: &[E]) -> Vec<Vec<E>> {
    group_by_assistant_started_rounds(entries, |entry| Some(entry.compact_role()), None)
}

/// `getPromptTooLongTokenGap`: the first text that reports "N tokens > M" (N above M).
pub fn get_prompt_too_long_token_gap(cause: &PromptTooLongCause) -> Option<i64> {
    cause
        .texts
        .iter()
        .find_map(|text| parse_prompt_too_long_token_gap(text))
}

fn parse_prompt_too_long_token_gap(message: &str) -> Option<i64> {
    static GAP: OnceLock<JsRegex> = OnceLock::new();
    let regex = GAP.get_or_init(|| {
        JsRegex::new(r"(\d[\d,]*)\s*tokens?\s*>\s*(\d[\d,]*)", "i")
            .expect("the pattern is a valid expression")
    });
    let captures = regex.captures(message)?;
    let number = |index: usize| -> Option<f64> {
        captures
            .get(index)?
            .as_str()
            .replace(',', "")
            .parse::<f64>()
            .ok()
    };
    let (actual, limit) = (number(1)?, number(2)?);
    if !actual.is_finite() || !limit.is_finite() || actual <= limit {
        return None;
    }
    Some((actual - limit).ceil() as i64)
}

/// The runtime's entry points over its own history (`RuntimeMessageEntry`), with the original's
/// `useMidConversationSystem` and the error object a too-long request failed with. They run the
/// cores above; the token estimate is the original's: the provider projection of the whole list
/// (`buildProviderRequestMessages`), whose error is thrown as the original throws it. The
/// truncation retry's logger is not ported (PORTING section 7, telemetry).
pub mod on_runtime {
    use zc_contracts::model::index::ModelMessageRole;

    use super::{
        CompactEntrySelection, CompactRuntimeEntry, PromptTooLongCause,
        select_compact_entries_after_prompt_too_long_core,
        select_compact_entries_for_initial_prompt_too_long_core,
        truncate_compact_summary_request_entries_after_prompt_too_long_core,
    };
    use crate::agent::message_history::{
        RuntimeMessageEntry, RuntimeMessageMessageEntry, RuntimeMessageSource,
        RuntimeOwnMessageSource, create_runtime_user_entry, invalidate_runtime_token_usage,
    };
    use crate::compact::manual::{CompactModelMessage, estimate_message_tokens};
    use crate::runtime::helpers::compact::CompactPostEntry;
    use crate::runtime::helpers::provider_request_messages::{
        BuildProviderRequestMessagesInput, build_provider_request_messages,
    };
    use crate::runtime::methods::compact::compact_model_messages;
    use crate::runtime::types::RuntimeError;
    use crate::system_reminder::source::SystemReminderSource;
    use zc_contracts::compact::index::CompactTrigger;

    fn source_str(source: RuntimeMessageSource) -> &'static str {
        match source {
            RuntimeMessageSource::SystemReminder(source) => source.as_str(),
            RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::SharedContext) => {
                "shared_context"
            }
            RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::RealUser) => "real_user",
            RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::LegacySynthetic) => {
                "legacy_synthetic"
            }
        }
    }

    fn is_prefix_source(source: RuntimeMessageSource) -> bool {
        matches!(
            source,
            RuntimeMessageSource::SystemReminder(
                SystemReminderSource::ContextPrefix | SystemReminderSource::SkillsListing
            )
        )
    }

    fn project(
        entries: &[RuntimeMessageEntry],
        use_mid_conversation_system: Option<bool>,
    ) -> Result<Vec<CompactModelMessage>, RuntimeError> {
        let projection = build_provider_request_messages(BuildProviderRequestMessagesInput {
            entries,
            apply_cache_control: Some(false),
            skip_cache_write: None,
            use_mid_conversation_system,
            loaded_tool_call_ids: None,
        })?;
        Ok(compact_model_messages(&projection.messages))
    }

    impl CompactRuntimeEntry for RuntimeMessageEntry {
        fn compact_role(&self) -> &str {
            match self {
                RuntimeMessageEntry::Attachment(_) => "user",
                RuntimeMessageEntry::Message(entry) => match entry.message.role {
                    ModelMessageRole::System => "system",
                    ModelMessageRole::User => "user",
                    ModelMessageRole::Assistant => "assistant",
                    ModelMessageRole::Tool => "tool",
                },
            }
        }

        /// `isRuntimeContextPrefixEntry`.
        fn is_context_prefix(&self) -> bool {
            match self {
                RuntimeMessageEntry::Attachment(entry) => is_prefix_source(entry.metadata.source),
                RuntimeMessageEntry::Message(entry) => match entry.message.role {
                    ModelMessageRole::System => true,
                    ModelMessageRole::User => match &entry.metadata {
                        Some(metadata) => is_prefix_source(metadata.source),
                        None => zc_contracts::model::index::model_message_content_to_text(
                            &entry.message.content,
                        )
                        .trim_start()
                        .starts_with("<system-reminder>"),
                    },
                    _ => false,
                },
            }
        }

        fn is_attachment(&self) -> bool {
            matches!(self, RuntimeMessageEntry::Attachment(_))
        }

        /// The entry's own provider messages (a projection error reads as none; the runtime's
        /// estimate goes through [`estimate_runtime_entry_tokens`], which throws it).
        fn provider_messages(&self) -> Vec<CompactModelMessage> {
            project(std::slice::from_ref(self), None).unwrap_or_default()
        }

        fn plain_user(content: &str) -> Self {
            RuntimeMessageEntry::Message(create_runtime_user_entry(
                zc_contracts::model::index::ModelMessageContent::Text(content.to_string()),
                None,
            ))
        }

        fn attachment_source(&self) -> Option<&str> {
            match self {
                RuntimeMessageEntry::Attachment(entry) => Some(source_str(entry.metadata.source)),
                RuntimeMessageEntry::Message(_) => None,
            }
        }

        fn is_query_scoped(&self) -> bool {
            matches!(self, RuntimeMessageEntry::Message(entry) if entry.query_scope.is_some())
        }
    }

    impl CompactPostEntry for RuntimeMessageEntry {
        /// `cloneCompactPreservedRuntimeEntry`: an assistant message's tokens invalidated.
        fn invalidated(&self) -> Self {
            match self {
                RuntimeMessageEntry::Message(entry)
                    if entry.message.role == ModelMessageRole::Assistant =>
                {
                    RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
                        tokens: entry.tokens.as_ref().map(invalidate_runtime_token_usage),
                        ..entry.clone()
                    })
                }
                other => other.clone(),
            }
        }
    }

    /// `estimateRuntimeEntryTokens(entries, { useMidConversationSystem })`.
    pub fn estimate_runtime_entry_tokens(
        entries: &[RuntimeMessageEntry],
        use_mid_conversation_system: bool,
    ) -> Result<i64, RuntimeError> {
        Ok(estimate_message_tokens(&project(
            entries,
            Some(use_mid_conversation_system),
        )?))
    }

    /// The texts `getPromptTooLongTokenGap(cause)` walks: per level `message` (the Rust error
    /// carries no `errorDetails` / `details` / `body` property), then `cause`, at most 7 levels.
    pub fn prompt_too_long_cause_from_error(error: &RuntimeError) -> PromptTooLongCause {
        let mut texts = Vec::new();
        let mut current = Some(error);
        for _ in 0..=6 {
            let Some(error) = current else {
                break;
            };
            texts.push(error.to_string());
            current = match error {
                RuntimeError::Thrown(thrown) => thrown.cause.as_deref(),
                RuntimeError::Cancelled(_) => None,
            };
        }
        PromptTooLongCause { texts }
    }

    /// `selectCompactEntriesAfterPromptTooLong({ currentGroupsPreserved, entries,
    /// promptTooLongCause, trigger, useMidConversationSystem })`.
    pub fn select_compact_entries_after_prompt_too_long(
        current_groups_preserved: usize,
        entries: &[RuntimeMessageEntry],
        prompt_too_long_cause: &RuntimeError,
        trigger: CompactTrigger,
        use_mid_conversation_system: bool,
    ) -> Result<Option<CompactEntrySelection<RuntimeMessageEntry>>, RuntimeError> {
        select_compact_entries_after_prompt_too_long_core(
            entries,
            &prompt_too_long_cause_from_error(prompt_too_long_cause),
            trigger,
            current_groups_preserved,
            &|group: &[RuntimeMessageEntry]| {
                estimate_runtime_entry_tokens(group, use_mid_conversation_system)
            },
        )
    }

    /// `selectCompactEntriesForInitialPromptTooLong({ entries, promptTooLongCause, trigger,
    /// useMidConversationSystem })`.
    pub fn select_compact_entries_for_initial_prompt_too_long(
        entries: &[RuntimeMessageEntry],
        prompt_too_long_cause: &RuntimeError,
        trigger: CompactTrigger,
        use_mid_conversation_system: bool,
    ) -> Result<Option<CompactEntrySelection<RuntimeMessageEntry>>, RuntimeError> {
        select_compact_entries_for_initial_prompt_too_long_core(
            entries,
            &prompt_too_long_cause_from_error(prompt_too_long_cause),
            trigger,
            &|group: &[RuntimeMessageEntry]| {
                estimate_runtime_entry_tokens(group, use_mid_conversation_system)
            },
        )
    }

    /// `truncateCompactSummaryRequestEntriesAfterPromptTooLong({ attempt, cause,
    /// entriesForSummary, useMidConversationSystem })`.
    pub fn truncate_compact_summary_request_entries_after_prompt_too_long(
        attempt: i64,
        cause: &RuntimeError,
        entries_for_summary: &[RuntimeMessageEntry],
        use_mid_conversation_system: bool,
    ) -> Result<Option<Vec<RuntimeMessageEntry>>, RuntimeError> {
        truncate_compact_summary_request_entries_after_prompt_too_long_core(
            attempt,
            &prompt_too_long_cause_from_error(cause),
            entries_for_summary,
            &|group: &[RuntimeMessageEntry]| {
                estimate_runtime_entry_tokens(group, use_mid_conversation_system)
            },
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::compact::manual::CompactToolCall;
    use zc_contracts::model::index::ModelMessageContent;

    /// A test entry: a provider message plus the prefix and attachment flags.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Entry {
        pub(crate) message: CompactModelMessage,
        pub(crate) prefix: bool,
        pub(crate) attachment: bool,
    }

    impl CompactRuntimeEntry for Entry {
        fn compact_role(&self) -> &str {
            if self.attachment {
                "user"
            } else {
                &self.message.role
            }
        }
        fn is_context_prefix(&self) -> bool {
            self.prefix
        }
        fn is_attachment(&self) -> bool {
            self.attachment
        }
        fn provider_messages(&self) -> Vec<CompactModelMessage> {
            vec![self.message.clone()]
        }
        fn plain_user(content: &str) -> Self {
            entry("user", content)
        }
    }

    pub(crate) fn entry(role: &str, text: &str) -> Entry {
        Entry {
            message: CompactModelMessage {
                role: role.to_string(),
                content: ModelMessageContent::Text(text.to_string()),
                tool_calls: None,
            },
            prefix: false,
            attachment: false,
        }
    }

    fn pad(text: &str, width: usize) -> String {
        format!("{text:.<width$}")
    }

    /// The conversation of lanes/t2/compact_pure_probe.ts (`entries`).
    pub(crate) fn probe_entries() -> Vec<Entry> {
        let mut call = entry("assistant", "a1");
        call.message.tool_calls = Some(vec![CompactToolCall {
            name: "Read".to_string(),
            input: serde_json::json!({ "file_path": "/w/a.txt" }),
        }]);
        vec![
            Entry {
                prefix: true,
                ..entry("system", "sys")
            },
            Entry {
                prefix: true,
                ..entry("user", "<system-reminder>\nctx\n</system-reminder>")
            },
            entry("user", &pad("q1", 100)),
            call,
            entry("tool", &"r".repeat(300)),
            entry("assistant", &pad("done1", 60)),
            entry("user", &pad("q2", 90)),
            entry("assistant", &pad("a2", 120)),
            entry("user", &pad("q3", 30)),
            entry("assistant", &pad("a3", 45)),
            entry("user", &pad("q4", 12)),
        ]
    }

    /// The probe's `show`: role initial and the first five characters.
    pub(crate) fn show(entries: &[Entry]) -> String {
        entries
            .iter()
            .map(|entry| {
                let text = model_message_content_to_text(&entry.message.content);
                let head: String = text.chars().take(5).collect();
                let role = if entry.attachment {
                    "x"
                } else {
                    &entry.message.role[..1]
                };
                format!("{role}:{head}")
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn shown(
        selection: Option<CompactEntrySelection<Entry>>,
    ) -> Option<(String, usize, String, usize)> {
        selection.map(|s| {
            (
                show(&s.entries_for_summary),
                s.groups_preserved,
                show(&s.preserved_entries),
                s.total_groups,
            )
        })
    }

    const ALL: &str =
        "s:sys u:<syst u:q1... a:a1 t:rrrrr a:done1 u:q2... a:a2... u:q3... a:a3... u:q4...";
    const KEEP1: &str = "s:sys u:<syst u:q1... a:a1 t:rrrrr a:done1 u:q2... a:a2... u:q3...";
    const KEEP2: &str = "s:sys u:<syst u:q1... a:a1 t:rrrrr a:done1 u:q2...";
    const KEEP3: &str = "s:sys u:<syst u:q1... a:a1 t:rrrrr";
    const KEPT1: &str = "a:a3... u:q4...";
    const KEPT2: &str = "a:a2... u:q3... a:a3... u:q4...";
    const KEPT3: &str = "a:done1 u:q2... a:a2... u:q3... a:a3... u:q4...";

    fn sel(summary: &str, groups: usize, kept: &str) -> Option<(String, usize, String, usize)> {
        Some((summary.to_string(), groups, kept.to_string(), 5))
    }

    /// `estimate.*`, `enough`, `select.*` of the probe.
    #[test]
    fn selection_equals_the_probe() {
        let entries = probe_entries();
        assert_eq!(estimate_runtime_entry_tokens(&entries), 278);
        let groups = [
            &entries[2..3],
            &entries[3..5],
            &entries[5..7],
            &entries[7..9],
            &entries[9..],
        ];
        assert_eq!(
            groups.map(estimate_runtime_entry_tokens),
            [34, 110, 50, 50, 19]
        );
        assert!(has_enough_runtime_entries_to_compact(&entries));
        assert!(has_enough_runtime_entries_to_compact(&entries[..4]));
        for minimum in [None, Some(3)] {
            let manual = select_compact_entries(&entries, minimum, CompactTrigger::Manual);
            assert_eq!(shown(Some(manual)), sel(ALL, 0, ""));
        }
        for trigger in [CompactTrigger::Auto, CompactTrigger::Reactive] {
            assert_eq!(
                shown(Some(select_compact_entries(&entries, None, trigger))),
                sel(KEEP1, 1, KEPT1)
            );
            assert_eq!(
                shown(Some(select_compact_entries(&entries, Some(3), trigger))),
                sel(KEEP3, 3, KEPT3)
            );
        }
    }

    /// `after.*` and `initial.*` of the probe.
    #[test]
    fn reselection_after_overflow_equals_the_probe() {
        let entries = probe_entries();
        let llama = PromptTooLongCause::message(
            "request (210000 tokens) exceeds the available context size (204800 tokens), try increasing it",
        );
        let gap = |n: i64| {
            PromptTooLongCause::message(&format!(
                "prompt is too long: {} tokens > 200,000 maximum",
                200_000 + n
            ))
        };
        let nested = PromptTooLongCause {
            texts: vec!["wrapper".to_string(), "1,234 tokens > 1,000".to_string()],
        };
        let auto = |cause: &PromptTooLongCause, current: usize| {
            shown(select_compact_entries_after_prompt_too_long(
                &entries,
                cause,
                CompactTrigger::Auto,
                current,
            ))
        };
        let cases = [
            (
                "llama",
                &llama,
                [sel(KEEP2, 2, KEPT2), sel(KEEP3, 3, KEPT3)],
                None,
            ),
            (
                "gap40",
                &gap(40),
                [sel(KEEP2, 2, KEPT2), sel(KEEP3, 3, KEPT3)],
                sel(KEEP2, 2, KEPT2),
            ),
            (
                "gap100",
                &gap(100),
                [sel(KEEP3, 3, KEPT3), sel(KEEP3, 3, KEPT3)],
                sel(KEEP3, 3, KEPT3),
            ),
            (
                "gap1000",
                &gap(1000),
                [sel(KEEP3, 3, KEPT3), sel(KEEP3, 3, KEPT3)],
                sel(KEEP3, 3, KEPT3),
            ),
            (
                "nested",
                &nested,
                [sel(KEEP3, 3, KEPT3), sel(KEEP3, 3, KEPT3)],
                sel(KEEP3, 3, KEPT3),
            ),
        ];
        for (name, cause, [one, two], initial) in cases {
            assert_eq!(auto(cause, 1), one, "{name}.1");
            assert_eq!(auto(cause, 2), two, "{name}.2");
            assert_eq!(auto(cause, 3), None, "{name}.3");
            let manual = select_compact_entries_after_prompt_too_long(
                &entries,
                cause,
                CompactTrigger::Manual,
                0,
            );
            assert!(manual.is_none(), "{name}.manual");
            let reactive = select_compact_entries_for_initial_prompt_too_long(
                &entries,
                cause,
                CompactTrigger::Reactive,
            );
            assert_eq!(shown(reactive), initial, "{name}.initial");
        }
    }

    /// `truncate.*` of the probe.
    #[test]
    fn truncation_equals_the_probe() {
        let entries = probe_entries();
        let llama = PromptTooLongCause::message(
            "request (210000 tokens) exceeds the available context size (204800 tokens)",
        );
        let gap =
            |n: i64| PromptTooLongCause::message(&format!("{} tokens > 200,000", 200_000 + n));
        let cases = [
            (
                &llama,
                "s:sys u:<syst u:[earl a:a1 t:rrrrr a:done1 u:q2... a:a2... u:q3... a:a3... u:q4...",
            ),
            (
                &gap(40),
                "s:sys u:<syst u:[earl a:done1 u:q2... a:a2... u:q3... a:a3... u:q4...",
            ),
            (&gap(1000), "s:sys u:<syst u:[earl a:a3... u:q4..."),
        ];
        for (cause, expected) in cases {
            let truncated =
                truncate_compact_summary_request_entries_after_prompt_too_long(0, cause, &entries);
            assert_eq!(truncated.map(|t| show(&t)).as_deref(), Some(expected));
            assert!(
                truncate_compact_summary_request_entries_after_prompt_too_long(3, cause, &entries)
                    .is_none()
            );
        }
        let marked =
            truncate_compact_summary_request_entries_after_prompt_too_long(0, &llama, &entries)
                .expect("the probe truncates");
        let again =
            truncate_compact_summary_request_entries_after_prompt_too_long(1, &llama, &marked);
        assert_eq!(
            again.map(|t| show(&t)).as_deref(),
            Some("s:sys u:<syst u:[earl a:done1 u:q2... a:a2... u:q3... a:a3... u:q4...")
        );
        assert!(
            truncate_compact_summary_request_entries_after_prompt_too_long(
                0,
                &llama,
                &entries[..5]
            )
            .is_some()
        );
    }

    #[test]
    fn token_gaps_follow_the_original_expression() {
        let cases = [
            (
                "prompt is too long: 137500 tokens > 135000 maximum",
                Some(2_500),
            ),
            ("1,234 TOKENS>1,000", Some(234)),
            ("5 token > 9", None),
            (
                "request (210000 tokens) exceeds the available context size",
                None,
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(
                get_prompt_too_long_token_gap(&PromptTooLongCause::message(text)),
                expected,
                "{text}"
            );
        }
    }
}
