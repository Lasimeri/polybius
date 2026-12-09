//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/synthetic-notice-metadata.ts` (95
//! lines): the metadata and semantics of a persisted synthetic user notice.
//!
//! Mapping: `Record<string, unknown>` is a JSON object; the spreads keep the original's key
//! order (the caller's keys first, then `runtimeMessage`, `source`, `visibility`, each assigned
//! in place when the caller already had the key, as a JavaScript spread does).
//!
//! Compiled now: [`build_synthetic_user_notice_message_metadata`],
//! [`build_synthetic_user_notice_semantics`], [`build_synthetic_user_notice_part_metadata`]
//! (ninth run): the whole file compiles.

use zc_contracts::interfaces::session_store_port::{
    MessageSemantics, MessageSemanticsKind, MessageSemanticsOrigin, MessageVisibility,
    SyntheticUserMessageSource, UiVisibility, Visibility,
};
use zc_json::value::{Map, Value};

use crate::runtime::helpers::runtime_reminders::runtime_metadata_for_synthetic_user_message_source;

/// `buildSyntheticUserNoticePartMetadata(source, visibility, metadata)`.
pub fn build_synthetic_user_notice_part_metadata(
    source: SyntheticUserMessageSource,
    visibility: MessageVisibility,
    metadata: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let mut next = metadata.cloned().unwrap_or_default();
    let runtime_message = match metadata.and_then(|metadata| metadata.get("runtimeMessage")) {
        Some(runtime_message) if !runtime_message.is_null() => runtime_message.clone(),
        _ => serde_json::to_value(runtime_metadata_for_synthetic_user_message_source(source))
            .expect("runtime metadata serializes to JSON"),
    };
    next.insert("runtimeMessage".to_string(), runtime_message);
    next.insert(
        "source".to_string(),
        Value::String(source.as_str().to_string()),
    );
    next.insert(
        "visibility".to_string(),
        Value::String(visibility.as_str().to_string()),
    );
    next
}

/// `buildSyntheticUserNoticeMessageMetadata(source, visibility, metadata)`.
pub fn build_synthetic_user_notice_message_metadata(
    source: SyntheticUserMessageSource,
    visibility: MessageVisibility,
    metadata: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let mut next = metadata.cloned().unwrap_or_default();
    next.shift_remove("runtimeMessage");
    next.insert(
        "source".to_string(),
        Value::String(source.as_str().to_string()),
    );
    next.insert(
        "visibility".to_string(),
        Value::String(visibility.as_str().to_string()),
    );
    next
}

/// `buildSyntheticUserNoticeSemantics(source, visibility)`.
pub fn build_synthetic_user_notice_semantics(
    source: SyntheticUserMessageSource,
    visibility: MessageVisibility,
) -> MessageSemantics {
    if source == SyntheticUserMessageSource::SharedContext {
        return MessageSemantics {
            origin: MessageSemanticsOrigin::Import,
            kind: MessageSemanticsKind::SharedContext,
            source: Some(source.as_str().to_string()),
            command_name: None,
            ui_visibility: UiVisibility::Hidden,
            provider_visibility: Visibility::Visible,
            transcript_visibility: Visibility::Visible,
        };
    }
    let provider_visible = visibility == MessageVisibility::ModelOnly;
    MessageSemantics {
        origin: MessageSemanticsOrigin::AgentRuntime,
        kind: synthetic_user_notice_kind(source),
        source: Some(source.as_str().to_string()),
        command_name: None,
        ui_visibility: if provider_visible {
            UiVisibility::Hidden
        } else {
            UiVisibility::Visible
        },
        provider_visibility: if provider_visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        },
        // A provider-visible user-role runtime context is not the user's transcript. Synthetic
        // notices such as fork / goal / background marked transcript-visible would be taken by
        // the v4 hydration for real user turns.
        transcript_visibility: if provider_visible {
            Visibility::Hidden
        } else {
            Visibility::Visible
        },
    }
}

/// `syntheticUserNoticeKind(source)`.
fn synthetic_user_notice_kind(source: SyntheticUserMessageSource) -> MessageSemanticsKind {
    match source {
        SyntheticUserMessageSource::BackgroundTask => MessageSemanticsKind::BackgroundNotification,
        SyntheticUserMessageSource::Fork => MessageSemanticsKind::ForkNotice,
        // goal_state_change is the runtime injection source the trajectory branch added (the
        // goal change notice of target.ts); it shares the system reminder semantics of
        // goal-continuation.
        SyntheticUserMessageSource::GoalStateChange => MessageSemanticsKind::SystemReminder,
        SyntheticUserMessageSource::GoalContinuation => MessageSemanticsKind::SystemReminder,
        SyntheticUserMessageSource::AgentListingDelta
        | SyntheticUserMessageSource::PluginReference
        | SyntheticUserMessageSource::BotTopicContext => MessageSemanticsKind::SystemReminder,
        SyntheticUserMessageSource::Rewind => MessageSemanticsKind::RewindNotice,
        SyntheticUserMessageSource::SelectionSideChat => MessageSemanticsKind::SystemReminder,
        SyntheticUserMessageSource::Subagent => MessageSemanticsKind::SubagentNotification,
        // The model-only runtime carrier from child to parent; if this were not listed, the
        // persisted message would get kind=undefined and a cold resume could not keep its
        // semantics.
        SyntheticUserMessageSource::SubagentMessage => MessageSemanticsKind::SubagentNotification,
        SyntheticUserMessageSource::TodoReminder => MessageSemanticsKind::TodoReminder,
        // A directly started launch turn does not take this synthetic-notice path (it needs
        // origin=real_user, kind=user_prompt, given directly by message persistence); the same
        // kind is registered here only to keep the match exhaustive.
        SyntheticUserMessageSource::WorkflowLaunch => MessageSemanticsKind::UserPrompt,
        SyntheticUserMessageSource::SharedContext => MessageSemanticsKind::SharedContext,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_json::value::json;

    /// Pinned by `lanes/t5/part2_probe.ts` (section `notice`): every source in both
    /// visibilities, and the message metadata with and without the caller's keys.
    #[test]
    fn the_notice_semantics_and_message_metadata_are_the_originals() {
        let mut printed = Vec::new();
        for source in SyntheticUserMessageSource::ALL.iter().copied() {
            for visibility in [MessageVisibility::ModelOnly, MessageVisibility::UserVisible] {
                printed.push(
                    serde_json::to_string(&build_synthetic_user_notice_semantics(
                        source, visibility,
                    ))
                    .expect("semantics serialize"),
                );
            }
        }
        assert_eq!(printed, NOTICE_SEMANTICS);

        let caller = json!({ "visibility": "x", "a": 1, "runtimeMessage": { "k": 1 }, "b": 2 });
        let caller = caller.as_object().expect("an object");
        let cases = [
            (None, r#"{"source":"fork","visibility":"model-only"}"#),
            (
                Some(caller),
                r#"{"visibility":"model-only","a":1,"b":2,"source":"fork"}"#,
            ),
        ];
        for (metadata, expected) in cases {
            let built = build_synthetic_user_notice_message_metadata(
                SyntheticUserMessageSource::Fork,
                MessageVisibility::ModelOnly,
                metadata,
            );
            assert_eq!(
                serde_json::to_string(&built).expect("metadata serializes"),
                expected
            );
        }
    }

    /// Pinned by `lanes/t5/part2_probe.ts` (rows `notice part ...`, run 2026-12-08): the
    /// caller's `runtimeMessage` keeps its place; otherwise each source's runtime metadata.
    #[test]
    fn the_notice_part_metadata_is_the_originals() {
        let caller = json!({ "visibility": "x", "a": 1, "runtimeMessage": { "k": 1 }, "b": 2 });
        let built = build_synthetic_user_notice_part_metadata(
            SyntheticUserMessageSource::Fork,
            MessageVisibility::ModelOnly,
            caller.as_object(),
        );
        assert_eq!(
            serde_json::to_string(&built).expect("metadata serializes"),
            r#"{"visibility":"model-only","a":1,"runtimeMessage":{"k":1},"b":2,"source":"fork"}"#
        );
        let printed: Vec<String> = SyntheticUserMessageSource::ALL
            .iter()
            .map(|source| {
                serde_json::to_string(&build_synthetic_user_notice_part_metadata(
                    *source,
                    MessageVisibility::UserVisible,
                    None,
                ))
                .expect("metadata serializes")
            })
            .collect();
        assert_eq!(printed, NOTICE_PART);
    }

    const NOTICE_PART: [&str; 14] = [
        r#"{"runtimeMessage":{"source":"agent_listing_delta"},"source":"agent_listing_delta","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"legacy_synthetic"},"source":"background_task","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"rewind_notice"},"source":"fork","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"goal_state_change"},"source":"goal_state_change","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"target_continuation"},"source":"goal-continuation","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"plugin_reference"},"source":"plugin_reference","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"bot_topic_context"},"source":"bot_topic_context","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"rewind_notice"},"source":"rewind","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"selection_side_chat"},"source":"selection_side_chat","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"queued_system_notification"},"source":"subagent","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"legacy_synthetic"},"source":"subagent_message","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"todo_reminder"},"source":"todo_reminder","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"rewind_notice"},"source":"workflow_launch","visibility":"user-visible"}"#,
        r#"{"runtimeMessage":{"source":"legacy_synthetic"},"source":"shared_context","visibility":"user-visible"}"#,
    ];

    const NOTICE_SEMANTICS: [&str; 28] = [
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"agent_listing_delta","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"agent_listing_delta","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"background_notification","source":"background_task","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"background_notification","source":"background_task","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"fork_notice","source":"fork","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"fork_notice","source":"fork","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"goal_state_change","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"goal_state_change","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"goal-continuation","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"goal-continuation","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"plugin_reference","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"plugin_reference","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"bot_topic_context","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"bot_topic_context","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"rewind_notice","source":"rewind","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"rewind_notice","source":"rewind","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"selection_side_chat","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"system_reminder","source":"selection_side_chat","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"subagent_notification","source":"subagent","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"subagent_notification","source":"subagent","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"subagent_notification","source":"subagent_message","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"subagent_notification","source":"subagent_message","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"todo_reminder","source":"todo_reminder","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"todo_reminder","source":"todo_reminder","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"agent_runtime","kind":"user_prompt","source":"workflow_launch","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}"#,
        r#"{"origin":"agent_runtime","kind":"user_prompt","source":"workflow_launch","uiVisibility":"visible","providerVisibility":"hidden","transcriptVisibility":"visible"}"#,
        r#"{"origin":"import","kind":"shared_context","source":"shared_context","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"visible"}"#,
        r#"{"origin":"import","kind":"shared_context","source":"shared_context","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"visible"}"#,
    ];
}
