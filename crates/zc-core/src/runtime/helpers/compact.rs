//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/compact.ts`: the phase and reason a
//! trigger implies, the failure reason a timeline row shows, and the history after a
//! compaction (context prefix, summary message, the kept rounds, the reminders).
//!
//! Differences: the functions are generic over
//! [`CompactRuntimeEntry`](super::compact_selection::CompactRuntimeEntry) (the runtime history is
//! not ported). `cloneCompactPreservedRuntimeEntry` clears a kept assistant message's token
//! usage; the entry type does that in
//! [`CompactPostEntry::invalidated`]. `maybeLocalMicrocompactRuntimeEntries` is not ported
//! (microcompaction is off in the original application). An error is shown by
//! [`compact_failure_reason_from_error`] as the original shows an `Error`; a value that is no
//! error (`"unknown"` in the original) cannot reach it in Rust.

use zc_contracts::compact::index::{CompactPhase, CompactReason, CompactTrigger};
use zc_contracts::errors::index::CoreError;

pub use super::compact_post_reminders::build_post_compact_read_state_reminder_entries;
pub use super::compact_preservation::count_compact_preserved_runtime_messages;
pub use super::compact_selection::{
    CompactEntrySelection, estimate_runtime_entry_tokens, get_runtime_entries_to_summarize,
    has_enough_runtime_entries_to_compact, select_compact_entries,
    select_compact_entries_after_prompt_too_long,
    select_compact_entries_for_initial_prompt_too_long,
    truncate_compact_summary_request_entries_after_prompt_too_long,
};
use super::compact_selection::{CompactRuntimeEntry, count_context_prefix_messages};

/// An entry the post-compaction history is built from.
pub trait CompactPostEntry: CompactRuntimeEntry {
    /// A kept assistant message without its provider token usage (`invalidateRuntimeTokenUsage`):
    /// the next automatic check estimates instead of trusting the usage of a request whose
    /// history is gone. Other entries are returned unchanged.
    fn invalidated(&self) -> Self;
}

/// `defaultCompactPhaseForTrigger`.
pub fn default_compact_phase_for_trigger(trigger: CompactTrigger) -> CompactPhase {
    match trigger {
        CompactTrigger::Auto => CompactPhase::PreRequest,
        CompactTrigger::Reactive => CompactPhase::Reactive,
        CompactTrigger::Manual | CompactTrigger::Partial | CompactTrigger::SessionMemory => {
            CompactPhase::StandaloneTurn
        }
    }
}

/// `defaultCompactReasonForTrigger`.
pub fn default_compact_reason_for_trigger(trigger: CompactTrigger) -> CompactReason {
    match trigger {
        CompactTrigger::Auto | CompactTrigger::SessionMemory => CompactReason::ContextLimit,
        CompactTrigger::Reactive => CompactReason::ProviderOverflow,
        CompactTrigger::Manual | CompactTrigger::Partial => CompactReason::UserRequested,
    }
}

/// `compactFailureReasonFromError`: a core error's type, else the message (`unknown` when
/// empty).
pub fn compact_failure_reason_from_error(error: &CompactFailureError) -> String {
    match error {
        CompactFailureError::Core(error) => error.type_.as_str().to_string(),
        CompactFailureError::Other(message) if !message.is_empty() => message.clone(),
        CompactFailureError::Other(_) => "unknown".to_string(),
    }
}

/// An error a compaction step failed with: a core error, or another error by its message.
#[derive(Debug, Clone)]
pub enum CompactFailureError {
    /// `isCoreError(error)`.
    Core(Box<CoreError>),
    /// Any other `Error`.
    Other(String),
}

impl CompactFailureError {
    /// The error's message.
    pub fn message(&self) -> &str {
        match self {
            CompactFailureError::Core(error) => &error.message,
            CompactFailureError::Other(message) => message,
        }
    }
}

/// `buildPostCompactRuntimeEntries`: the context prefix (by its marking, so a user's literal
/// `<system-reminder>` text is not kept by the text rule), the summary, the kept rounds (usage
/// cleared) and the reminders.
pub fn build_post_compact_runtime_entries<E: CompactPostEntry>(
    active_entries: &[E],
    summary_entry: &E,
    post_compact_reminder_entries: &[E],
    preserved_entries: &[E],
) -> Vec<E> {
    let prefix_count = count_context_prefix_messages(active_entries);
    let mut out = active_entries[..prefix_count].to_vec();
    out.push(summary_entry.clone());
    out.extend(preserved_entries.iter().map(CompactPostEntry::invalidated));
    out.extend(post_compact_reminder_entries.iter().cloned());
    out
}

/// `getTrailingRuntimeUserEntries`: the user messages and attachments at the end.
pub fn get_trailing_runtime_user_entries<E: CompactRuntimeEntry>(entries: &[E]) -> Vec<E> {
    let trailing = entries
        .iter()
        .rev()
        .take_while(|entry| entry.is_attachment() || entry.compact_role() == "user")
        .count();
    entries[entries.len() - trailing..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::super::compact_selection::tests::{Entry, entry, probe_entries, show};
    use super::*;
    use zc_contracts::errors::index::{CoreErrorType, create_core_error};

    impl CompactPostEntry for Entry {
        fn invalidated(&self) -> Self {
            self.clone()
        }
    }

    /// `trailingUsers`, `postEntries` and `failureReason` of lanes/t2/compact_pure_probe.ts.
    #[test]
    fn post_entries_equal_the_probe() {
        let entries = probe_entries();
        assert_eq!(
            show(&get_trailing_runtime_user_entries(&entries)),
            "u:q4..."
        );
        let reminder = Entry {
            attachment: true,
            ..entry("user", "REMIND")
        };
        let post = build_post_compact_runtime_entries(
            &entries,
            &entry("user", "SUMMARY"),
            &[reminder],
            &entries[9..],
        );
        assert_eq!(show(&post), "s:sys u:<syst u:SUMMA a:a3... u:q4... x:REMIN");
        let reasons = [
            CompactFailureError::Other("summary endpoint down".to_string()),
            CompactFailureError::Other(String::new()),
        ]
        .map(|error| compact_failure_reason_from_error(&error));
        assert_eq!(reasons, ["summary endpoint down", "unknown"]);
        let core = create_core_error(CoreErrorType::ModelContextExceeded, "x", None);
        assert_eq!(
            compact_failure_reason_from_error(&CompactFailureError::Core(Box::new(core))),
            "model_context_exceeded"
        );
    }

    #[test]
    fn triggers_imply_phase_and_reason() {
        let cases = [
            (CompactTrigger::Manual, "standalone_turn", "user_requested"),
            (CompactTrigger::Auto, "pre_request", "context_limit"),
            (CompactTrigger::Reactive, "reactive", "provider_overflow"),
            (CompactTrigger::Partial, "standalone_turn", "user_requested"),
            (
                CompactTrigger::SessionMemory,
                "standalone_turn",
                "context_limit",
            ),
        ];
        for (trigger, phase, reason) in cases {
            assert_eq!(default_compact_phase_for_trigger(trigger).as_str(), phase);
            assert_eq!(default_compact_reason_for_trigger(trigger).as_str(), reason);
        }
    }
}
