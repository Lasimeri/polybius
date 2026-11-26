//! Port of `packages/shared/src/conversation-message-projection-policy.ts`: how a persisted
//! message is projected (real user input, visible assistant text, provider context only,
//! timeline only, hidden synthetic).
//!
//! The message shapes are structural in TypeScript (any object with these optional fields);
//! here they deserialize from a message's JSON leniently: a string or boolean field of another
//! JSON type reads as absent (the TypeScript comparisons with string / `true` literals fail for
//! such values as well). `info.summary` keeps absent apart from `null`
//! (`info.summary !== undefined`).

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_json::number::is_js_whitespace;

/// The projection of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConversationMessageProjectionPolicy {
    /// `"realUserInput"`
    RealUserInput,
    /// `"visibleAssistant"`
    VisibleAssistant,
    /// `"providerContextOnly"`
    ProviderContextOnly,
    /// `"timelineOnly"`
    TimelineOnly,
    /// `"hiddenSynthetic"`
    HiddenSynthetic,
}

fn lenient_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::String(text) => Some(text),
        _ => None,
    })
}

fn lenient_bool<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<bool>, D::Error> {
    Ok(Value::deserialize(deserializer)?.as_bool())
}

fn lenient_semantics<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ConversationProjectionMessageSemantics>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(if value.is_object() {
        serde_json::from_value(value).ok()
    } else {
        None
    })
}

fn lenient_parts<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<ConversationProjectionPart>>, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::Array(items) => Some(
            items
                .into_iter()
                .map(|item| serde_json::from_value(item).unwrap_or_default())
                .collect(),
        ),
        _ => None,
    })
}

/// The `info` of a projected message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationProjectionMessageInfo {
    /// The message metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// The role.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub role: Option<String>,
    /// The semantics.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_semantics"
    )]
    pub semantics: Option<ConversationProjectionMessageSemantics>,
    /// The source.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub source: Option<String>,
    /// The compaction summary (any value, `null` included, marks a summary).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub summary: Maybe<Value>,
    /// Whether the message is synthetic.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_bool"
    )]
    pub synthetic: Option<bool>,
    /// The visibility.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub visibility: Option<String>,
}

/// A message as the projection sees it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversationProjectionMessage {
    /// The message info.
    pub info: ConversationProjectionMessageInfo,
    /// The parts.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_parts"
    )]
    pub parts: Option<Vec<ConversationProjectionPart>>,
}

/// The semantics of a message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationProjectionMessageSemantics {
    /// The kind.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub kind: Option<String>,
    /// The origin.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub origin: Option<String>,
    /// The provider visibility.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub provider_visibility: Option<String>,
    /// The source.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub source: Option<String>,
    /// The transcript visibility.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub transcript_visibility: Option<String>,
    /// The UI visibility.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub ui_visibility: Option<String>,
}

/// A part as the projection sees it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationProjectionPart {
    /// Whether the part is ignored.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_bool"
    )]
    pub ignored: Option<bool>,
    /// The part metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// The summary message of a compaction part.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub summary_message_id: Option<String>,
    /// Whether the part is synthetic.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_bool"
    )]
    pub synthetic: Option<bool>,
    /// The text.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub text: Option<String>,
    /// The timeline type.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub timeline_type: Option<String>,
    /// The part type.
    #[serde(
        rename = "type",
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_string"
    )]
    pub type_: Option<String>,
}

const MODEL_ONLY_VISIBILITY: &str = "model-only";
const FORK_SOURCE: &str = "fork";
const GOAL_CONTINUATION_REMINDER_PREFIX: &str = "<system-reminder source=\"goal-continuation\">";
const GOAL_CONTINUATION_TEXT_MARKER: &str = "Continue working toward the active session goal.";
const GOAL_STATE_TEXT_MARKER: &str = "Current session goal state";
const TASK_NOTIFICATION_PREFIX: &str = "<task-notification>";
const SUBAGENT_NOTIFICATION_PREFIX: &str = "<subagent-notification>";
const REWIND_NOTICE_MARKERS: [&str; 2] =
    ["Conversation rewind applied.", "Workspace rewind applied."];

const PROVIDER_CONTEXT_SYNTHETIC_SOURCES: [&str; 19] = [
    "agent_listing_delta",
    "agent_control_message",
    "background_task",
    "goal-continuation",
    "goal_completion_verification",
    "goal_state_change",
    "plugin_reference",
    "bot_topic_context",
    "queued_system_notification",
    "resume_goal_state",
    "resume_referenced_session_context",
    "rewind",
    "selection_side_chat",
    "subagent",
    "subagent_message",
    "target_continuation",
    "task_notification",
    "task_status",
    "todo_reminder",
];

const MODEL_ONLY_TURN_TRIGGER_SOURCES: [&str; 6] = [
    "background_task",
    "task_notification",
    "subagent",
    "subagent_message",
    "goal-continuation",
    "target_continuation",
];

/// How a message is projected.
pub fn get_conversation_message_projection_policy(
    message: &ConversationProjectionMessage,
) -> ConversationMessageProjectionPolicy {
    use ConversationMessageProjectionPolicy as Policy;
    let info = &message.info;
    let parts = message.parts.as_deref().unwrap_or(&[]);
    let semantics = info.semantics.as_ref();

    if semantics.and_then(|s| s.kind.as_deref()) == Some("compact_summary")
        || !info.summary.is_absent()
    {
        return Policy::ProviderContextOnly;
    }

    if let Some(semantics) = semantics {
        if semantics.kind.as_deref() == Some("timeline_event") {
            return Policy::TimelineOnly;
        }
        if semantics.origin.as_deref() == Some("real_user")
            && info.synthetic != Some(true)
            && info.visibility.as_deref() != Some(MODEL_ONLY_VISIBILITY)
        {
            return Policy::RealUserInput;
        }
        if info.role.as_deref() == Some("assistant")
            && semantics.kind.as_deref() == Some("assistant_response")
            && semantics.ui_visibility.as_deref() == Some("visible")
            && semantics.transcript_visibility.as_deref() == Some("visible")
        {
            // A normal assistant message goes both into the provider context and the visible
            // transcript; providerVisibility must not classify it as model-only first, or a
            // late-subscribing cold hydration loses the text.
            return Policy::VisibleAssistant;
        }
        if semantics.provider_visibility.as_deref() == Some("visible") {
            return Policy::ProviderContextOnly;
        }
        if semantics.kind.as_deref() == Some("fork_notice") {
            return Policy::TimelineOnly;
        }
        if semantics.origin.as_deref() == Some("agent_runtime")
            || semantics.ui_visibility.as_deref() == Some("hidden")
            || semantics.transcript_visibility.as_deref() == Some("hidden")
        {
            return Policy::HiddenSynthetic;
        }
    }

    if info.visibility.as_deref() == Some(MODEL_ONLY_VISIBILITY) || has_model_only_part(parts) {
        return Policy::ProviderContextOnly;
    }

    if is_timeline_only_message(info, parts) {
        return Policy::TimelineOnly;
    }

    let source = message_source(info, parts);
    if source == Some(FORK_SOURCE) {
        return Policy::TimelineOnly;
    }
    if source.is_some_and(|source| PROVIDER_CONTEXT_SYNTHETIC_SOURCES.contains(&source)) {
        return Policy::ProviderContextOnly;
    }

    if has_legacy_system_reminder_context_text(parts) {
        return Policy::ProviderContextOnly;
    }

    let synthetic =
        info.synthetic == Some(true) || parts.iter().any(|part| part.synthetic == Some(true));
    if synthetic && has_legacy_notification_context_text(parts) {
        return Policy::ProviderContextOnly;
    }
    if synthetic {
        return Policy::HiddenSynthetic;
    }

    if info.role.as_deref() == Some("assistant") {
        Policy::VisibleAssistant
    } else {
        Policy::RealUserInput
    }
}

/// Whether the message starts a real user turn.
pub fn is_conversation_real_user_turn_starter(message: &ConversationProjectionMessage) -> bool {
    message.info.role.as_deref() == Some("user")
        && get_conversation_message_projection_policy(message)
            == ConversationMessageProjectionPolicy::RealUserInput
}

/// The single source policy of provider-context user carriers that really start an independent
/// model-only turn. Live and cold paths must both use this one criterion, or cold recovery
/// skips the carrier message id and makes up a temporary turn identity.
pub fn get_conversation_model_only_turn_trigger_source(
    message: &ConversationProjectionMessage,
) -> Option<String> {
    if message.info.role.as_deref() != Some("user") {
        return None;
    }
    if get_conversation_message_projection_policy(message)
        != ConversationMessageProjectionPolicy::ProviderContextOnly
    {
        return None;
    }
    let parts = message.parts.as_deref().unwrap_or(&[]);
    if let Some(source) = message_source(&message.info, parts)
        && MODEL_ONLY_TURN_TRIGGER_SOURCES.contains(&source)
    {
        return Some(source.to_owned());
    }
    // Legacy data has no source tag: the notification text prefix still restores the existing
    // background wake meaning.
    if has_legacy_notification_context_text(parts) {
        return Some("background_task".to_owned());
    }
    None
}

/// Whether the message is provider context only.
pub fn is_conversation_provider_context_only_message(
    message: &ConversationProjectionMessage,
) -> bool {
    get_conversation_message_projection_policy(message)
        == ConversationMessageProjectionPolicy::ProviderContextOnly
}

/// Whether the message is timeline only.
pub fn is_conversation_timeline_only_message(message: &ConversationProjectionMessage) -> bool {
    get_conversation_message_projection_policy(message)
        == ConversationMessageProjectionPolicy::TimelineOnly
}

/// Whether the message is hidden synthetic content.
pub fn is_conversation_hidden_synthetic_message(message: &ConversationProjectionMessage) -> bool {
    get_conversation_message_projection_policy(message)
        == ConversationMessageProjectionPolicy::HiddenSynthetic
}

fn is_timeline_only_message(
    info: &ConversationProjectionMessageInfo,
    parts: &[ConversationProjectionPart],
) -> bool {
    if info
        .semantics
        .as_ref()
        .and_then(|semantics| semantics.kind.as_deref())
        == Some("timeline_event")
    {
        return true;
    }
    let info_metadata = metadata_record(info.metadata.as_ref());
    if info.source.as_deref() == Some(FORK_SOURCE)
        || string_value(info_metadata.and_then(|m| m.get("source"))) == Some(FORK_SOURCE)
    {
        return true;
    }
    parts.iter().any(|part| {
        let metadata = metadata_record(part.metadata.as_ref());
        part.type_.as_deref() == Some("timeline")
            || has_session_fork_context(part.metadata.as_ref())
            || (part.type_.as_deref() == Some("compaction")
                && (metadata
                    .and_then(|m| m.get("timelineStatus"))
                    .is_some_and(Value::is_string)
                    || part.summary_message_id.is_some()))
    })
}

fn has_model_only_part(parts: &[ConversationProjectionPart]) -> bool {
    parts.iter().any(|part| {
        let metadata = metadata_record(part.metadata.as_ref());
        metadata
            .and_then(|m| m.get("visibility"))
            .and_then(Value::as_str)
            == Some(MODEL_ONLY_VISIBILITY)
            || string_value(metadata.and_then(|m| m.get("source"))) == Some("goal-continuation")
    })
}

fn message_source<'a>(
    info: &'a ConversationProjectionMessageInfo,
    parts: &'a [ConversationProjectionPart],
) -> Option<&'a str> {
    info.source
        .as_deref()
        .or_else(|| {
            string_value(metadata_record(info.metadata.as_ref()).and_then(|m| m.get("source")))
        })
        .or_else(|| {
            info.semantics
                .as_ref()
                .and_then(|semantics| semantics.source.as_deref())
        })
        .or_else(|| {
            parts.iter().find_map(|part| {
                string_value(metadata_record(part.metadata.as_ref()).and_then(|m| m.get("source")))
            })
        })
}

fn has_legacy_system_reminder_context_text(parts: &[ConversationProjectionPart]) -> bool {
    let text = text_from_parts(parts);
    let text = text.trim_start_matches(is_js_whitespace);
    text.starts_with(GOAL_CONTINUATION_REMINDER_PREFIX)
        || (text.starts_with("<system-reminder>")
            && (text.contains(GOAL_CONTINUATION_TEXT_MARKER)
                || text.contains(GOAL_STATE_TEXT_MARKER)))
        || REWIND_NOTICE_MARKERS
            .iter()
            .any(|marker| text.contains(marker))
}

fn has_legacy_notification_context_text(parts: &[ConversationProjectionPart]) -> bool {
    let text = text_from_parts(parts);
    let text = text.trim_start_matches(is_js_whitespace);
    text.starts_with(TASK_NOTIFICATION_PREFIX) || text.starts_with(SUBAGENT_NOTIFICATION_PREFIX)
}

fn text_from_parts(parts: &[ConversationProjectionPart]) -> String {
    parts
        .iter()
        .filter(|part| part.type_.as_deref() == Some("text") && part.ignored != Some(true))
        .map(|part| part.text.as_deref().unwrap_or(""))
        .collect()
}

fn has_session_fork_context(metadata: Option<&Value>) -> bool {
    metadata_record(metadata)
        .and_then(|m| m.get("forkContext"))
        .and_then(Value::as_object)
        .is_some_and(|fork| fork.get("kind").and_then(Value::as_str) == Some("session_fork"))
}

fn metadata_record(value: Option<&Value>) -> Option<&serde_json::Map<String, Value>> {
    value.and_then(Value::as_object)
}

fn string_value(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn message(value: Value) -> ConversationProjectionMessage {
        serde_json::from_value(value).expect("a projection message")
    }

    fn policy(value: Value) -> ConversationMessageProjectionPolicy {
        get_conversation_message_projection_policy(&message(value))
    }

    #[test]
    fn classifies_messages() {
        use ConversationMessageProjectionPolicy as P;
        let cases = [
            (
                json!({"info": {"role": "user"}, "parts": [{"type": "text", "text": "hi"}]}),
                P::RealUserInput,
            ),
            (json!({"info": {"role": "assistant"}}), P::VisibleAssistant),
            (
                json!({"info": {"role": "assistant", "summary": null}}),
                P::ProviderContextOnly,
            ),
            (
                json!({"info": {"semantics": {"kind": "timeline_event"}}}),
                P::TimelineOnly,
            ),
            (
                json!({"info": {"role": "assistant", "semantics": {"kind": "assistant_response",
                "uiVisibility": "visible", "transcriptVisibility": "visible",
                "providerVisibility": "visible"}}}),
                P::VisibleAssistant,
            ),
            (
                json!({"info": {"semantics": {"origin": "agent_runtime"}}}),
                P::HiddenSynthetic,
            ),
            (
                json!({"info": {"role": "user", "visibility": "model-only"}}),
                P::ProviderContextOnly,
            ),
            (
                json!({"info": {"role": "user", "metadata": {"source": "fork"}}}),
                P::TimelineOnly,
            ),
            (
                json!({"info": {"role": "user"}, "parts": [{"type": "compaction",
                "summaryMessageId": "m"}]}),
                P::TimelineOnly,
            ),
            (
                json!({"info": {"role": "user", "source": "todo_reminder"}}),
                P::ProviderContextOnly,
            ),
            (
                json!({"info": {"role": "user"}, "parts": [{"type": "text",
                "text": "  <system-reminder>Current session goal state: x"}]}),
                P::ProviderContextOnly,
            ),
            (
                json!({"info": {"role": "user", "synthetic": true}, "parts": [{"type": "text",
                "text": "<task-notification>done"}]}),
                P::ProviderContextOnly,
            ),
            (
                json!({"info": {"role": "user", "synthetic": true}}),
                P::HiddenSynthetic,
            ),
            (
                json!({"info": {"role": 5, "synthetic": "yes"}, "parts": "bad"}),
                P::RealUserInput,
            ),
        ];
        for (value, expected) in cases {
            assert_eq!(policy(value.clone()), expected, "{value}");
        }
    }

    #[test]
    fn model_only_turn_triggers() {
        let background = message(json!({"info": {"role": "user", "source": "subagent"}}));
        assert_eq!(
            get_conversation_model_only_turn_trigger_source(&background).as_deref(),
            Some("subagent")
        );
        let legacy = message(json!({"info": {"role": "user", "synthetic": true},
            "parts": [{"type": "text", "text": "<subagent-notification>x"}]}));
        assert_eq!(
            get_conversation_model_only_turn_trigger_source(&legacy).as_deref(),
            Some("background_task")
        );
        let todo = message(json!({"info": {"role": "user", "source": "todo_reminder"}}));
        assert_eq!(get_conversation_model_only_turn_trigger_source(&todo), None);
        assert!(is_conversation_provider_context_only_message(&todo));
        let real = message(json!({"info": {"role": "user"}}));
        assert!(is_conversation_real_user_turn_starter(&real));
        assert!(!is_conversation_timeline_only_message(&real));
        assert!(!is_conversation_hidden_synthetic_message(&real));
    }
}
