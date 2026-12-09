//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/compact.ts`: the phase and reason a
//! trigger implies, the failure reason a timeline row shows, and the history after a
//! compaction (context prefix, summary message, the kept rounds, the reminders).
//!
//! Differences: the functions are generic over
//! [`CompactRuntimeEntry`](super::compact_selection::CompactRuntimeEntry) (the runtime history is
//! not ported). `cloneCompactPreservedRuntimeEntry` clears a kept assistant message's token
//! usage; the entry type does that in
//! [`CompactPostEntry::invalidated`]. `maybeLocalMicrocompactRuntimeEntries` (with
//! `RuntimeMicrocompactResult`) is ported over the runtime history in the inner module
//! `on_runtime` over lane t8's `crate::compact::microcompact::maybe_local_microcompact_messages`.
//! An error is shown by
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

pub use on_runtime::*;

/// `maybeLocalMicrocompactRuntimeEntries` over the runtime history (`RuntimeMessageEntry`).
pub mod on_runtime {
    use std::collections::{HashMap, HashSet};

    use zc_contracts::model::index::{ModelMessageContent, ModelMessageRole};

    use crate::agent::message_history::{RuntimeMessageEntry, clone_model_message_content};
    use crate::compact::microcompact::{
        LocalMicrocompactBoundaryPayload, LocalMicrocompactDecision, LocalMicrocompactPolicyConfig,
        MaybeLocalMicrocompactMessagesInput, maybe_local_microcompact_messages,
    };
    use crate::runtime::helpers::provider_request_messages::{
        BuildProviderRequestMessagesInput, build_provider_request_messages,
    };
    use crate::runtime::types::RuntimeError;

    /// `RuntimeMicrocompactResult`.
    #[derive(Debug, Clone)]
    pub struct RuntimeMicrocompactResult {
        /// `decision`.
        pub decision: LocalMicrocompactDecision,
        /// `entries`.
        pub entries: Vec<RuntimeMessageEntry>,
        /// `payload?`.
        pub payload: Option<LocalMicrocompactBoundaryPayload>,
    }

    /// The input of `maybeLocalMicrocompactRuntimeEntries`.
    #[derive(Debug, Clone, Copy)]
    pub struct MaybeLocalMicrocompactRuntimeEntriesInput<'a> {
        /// `config?`.
        pub config: Option<&'a LocalMicrocompactPolicyConfig>,
        /// `entries`.
        pub entries: &'a [RuntimeMessageEntry],
        /// `lastAssistantCompletedAtMs?`.
        pub last_assistant_completed_at_ms: Option<i64>,
        /// `nowMs?`.
        pub now_ms: Option<i64>,
        /// `useMidConversationSystem?`.
        pub use_mid_conversation_system: Option<bool>,
    }

    /// `maybeLocalMicrocompactRuntimeEntries(input)`. `Result`: the Rust projection
    /// (`build_provider_request_messages`) reports a malformed entry as an error where the
    /// original throws.
    pub fn maybe_local_microcompact_runtime_entries(
        input: MaybeLocalMicrocompactRuntimeEntriesInput<'_>,
    ) -> Result<RuntimeMicrocompactResult, RuntimeError> {
        let projection = build_provider_request_messages(BuildProviderRequestMessagesInput {
            entries: input.entries,
            apply_cache_control: Some(false),
            skip_cache_write: None,
            use_mid_conversation_system: input.use_mid_conversation_system,
            loaded_tool_call_ids: None,
        })?;
        let source_entries = &projection.source_entries;
        let result = maybe_local_microcompact_messages(MaybeLocalMicrocompactMessagesInput {
            config: input.config,
            last_assistant_completed_at_ms: input.last_assistant_completed_at_ms,
            messages: &projection.messages,
            // Candidate classification reads the authoritative target identity; the token
            // estimate keeps using the real provider wrapping.
            resolve_tool_result_name: Some(&|message, index| match source_entries.get(index) {
                Some(Some(RuntimeMessageEntry::Message(source))) => {
                    source.message.tool_name.clone()
                }
                _ => message.tool_name.clone(),
            }),
            now_ms: input.now_ms,
        });

        let Some(payload) = result.payload else {
            return Ok(RuntimeMicrocompactResult {
                decision: result.decision,
                entries: input.entries.to_vec(),
                payload: None,
            });
        };

        let mut entries = input.entries.to_vec();
        let cleared_tool_call_ids: HashSet<&str> = payload
            .cleared_tool_call_ids
            .iter()
            .map(String::as_str)
            .collect();
        let cleared_content_by_tool_call_id: HashMap<String, ModelMessageContent> = result
            .messages
            .iter()
            .filter(|message| message.role == ModelMessageRole::Tool)
            .filter_map(|message| {
                let tool_call_id = message.tool_call_id.as_ref()?;
                (!tool_call_id.is_empty() && cleared_tool_call_ids.contains(tool_call_id.as_str()))
                    .then(|| {
                        (
                            tool_call_id.clone(),
                            clone_model_message_content(&message.content),
                        )
                    })
            })
            .collect();

        for entry in entries.iter_mut() {
            let RuntimeMessageEntry::Message(message_entry) = entry else {
                continue;
            };
            if message_entry.message.role != ModelMessageRole::Tool {
                continue;
            }
            let Some(tool_call_id) = message_entry
                .message
                .tool_call_id
                .as_ref()
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            let Some(cleared_content) = cleared_content_by_tool_call_id.get(tool_call_id) else {
                continue;
            };
            // Microcompaction changes only the cleared tool results: copy on write of that
            // entry, without a deep copy of the whole history.
            message_entry.message.content = cleared_content.clone();
        }

        Ok(RuntimeMicrocompactResult {
            decision: result.decision,
            entries,
            payload: Some(payload),
        })
    }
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

    /// `applied` and `disabled` of lanes/t5/microcompact_runtime_probe.ts (run 2026-12-08).
    #[test]
    fn runtime_microcompact_equals_the_probe() {
        use crate::agent::message_history::RuntimeMessageEntry;
        use crate::compact::microcompact::LocalMicrocompactPolicyConfig;
        use serde_json::{Value, json};

        let big = "x".repeat(4000);
        let mut raw = vec![json!({ "message": { "role": "user", "content": "read the files" } })];
        for n in 1..=3 {
            raw.push(json!({ "message": { "role": "assistant", "content": "",
                "toolCalls": [{ "id": format!("call_{n}"), "name": "Read",
                    "input": { "path": format!("f{n}") } }] } }));
            raw.push(
                json!({ "message": { "role": "tool", "content": format!("{big}{n}"),
                "toolCallId": format!("call_{n}"), "toolName": "Read" } }),
            );
        }
        raw.push(json!({ "message": { "role": "assistant", "content": "done" } }));
        let entries: Vec<RuntimeMessageEntry> = raw
            .into_iter()
            .map(|value| serde_json::from_value(value).expect("entry"))
            .collect();
        let config = LocalMicrocompactPolicyConfig {
            threshold_tokens: Some(100),
            keep_recent_tool_results: Some(1),
            min_token_savings: Some(1),
            ..LocalMicrocompactPolicyConfig::default()
        };
        let disabled_config = LocalMicrocompactPolicyConfig {
            enabled: Some(false),
            ..config.clone()
        };
        let run = |config: &LocalMicrocompactPolicyConfig| {
            let result = maybe_local_microcompact_runtime_entries(
                MaybeLocalMicrocompactRuntimeEntriesInput {
                    config: Some(config),
                    entries: &entries,
                    last_assistant_completed_at_ms: None,
                    now_ms: Some(1000),
                    use_mid_conversation_system: None,
                },
            )
            .expect("microcompact");
            let contents: Vec<String> = result
                .entries
                .iter()
                .map(|entry| match entry {
                    RuntimeMessageEntry::Message(message) => match &message.message.content {
                        zc_contracts::model::index::ModelMessageContent::Text(text) => {
                            text.chars().take(40).collect()
                        }
                        other => format!("{other:?}"),
                    },
                    RuntimeMessageEntry::Attachment(_) => "attachment".to_string(),
                })
                .collect();
            json!({
                "decision": serde_json::to_value(result.decision).expect("decision"),
                "payload": result.payload.map_or(Value::Null, |payload| {
                    serde_json::to_value(payload).expect("payload")
                }),
                "contents": contents,
            })
        };
        let x40 = "x".repeat(40);
        let cleared = "[Old tool result content cleared]";
        assert_eq!(
            run(&config),
            json!({
                "decision": { "estimatedTokenCount": 4027, "reason": "applied",
                    "thresholdTokens": 100, "trigger": "token_pressure" },
                "payload": { "clearedMessageCount": 2, "clearedToolCallIds": ["call_1", "call_2"],
                    "keptToolCallIds": ["call_3"], "postMicrocompactTokenCount": 1381,
                    "preMicrocompactTokenCount": 4027, "strategy": "local_tool_result_clear",
                    "tokensSaved": 2646, "trigger": "token_pressure" },
                "contents": ["read the files", "", cleared, "", cleared, "", x40, "done"],
            })
        );
        assert_eq!(
            run(&disabled_config),
            json!({
                "decision": { "estimatedTokenCount": 4027, "reason": "disabled",
                    "thresholdTokens": 100 },
                "payload": null,
                "contents": ["read the files", "", x40, "", x40, "", x40, "done"],
            })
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
