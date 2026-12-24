//! Port of `packages/shared/src/zcode-session-visible-content.ts`: the compatibility surface of
//! the old protocol (transition period): goal iteration and visible message projection.
//!
//! Consumers: zcodeTaskServiceAdapter / zcodeSessionProjection / zcodeTaskIndexSyncer and the
//! session-mapper of the CLI bootstrap. textFromZCodeMessageParts moved to
//! zcode-protocol-legacy-types.ts (the surviving surface). This file lives as long as the old
//! projection stack.
//!
//! Differences from the TypeScript:
//! - The functions read messages and goals through their JSON form (`serde_json::to_value`),
//!   the same structural view the TypeScript takes of `message.info.*` and `part.*`; this keeps
//!   them independent of how the Rust message enums name their variants. The text of a message
//!   is the concatenation of its `text` parts, exactly `textFromZCodeMessageParts`.
//! - Options objects are the structs [`ZCodeUserVisibleMessagesOptions`],
//!   [`ZCodeGoalIterationOptions`], [`ZCodeGoalActiveIterationCountInput`] and
//!   [`ZCodeVisibleSessionTitleInput`]. The returned `Map<string, number>` is a `Vec` of
//!   (assistant message id, iteration) pairs in insertion order.
//! - `String.prototype.slice(0, 80)` counts UTF-16 units (`zc_json::utf16`).

use serde::Serialize;
use serde_json::Value;
use zc_libs::locale_compare::{CompareOptions, locale_compare};

use crate::conversation_message_projection_policy::{
    ConversationMessageProjectionPolicy, ConversationProjectionMessage,
    get_conversation_message_projection_policy,
};
use crate::zcode_protocol::index::ZCodeSessionGoal;
use crate::zcode_protocol_legacy_types::ZCodeMessageWithParts;

const GOAL_CONTINUATION_REMINDER_PREFIX: &str = "<system-reminder source=\"goal-continuation\">";
const GOAL_CONTINUATION_TEXT_MARKER: &str = "Continue working toward the active session goal.";
const GOAL_STATE_TEXT_MARKER: &str = "Current session goal state";
const SUBAGENT_MESSAGE_SOURCE: &str = "subagent_message";

/// The JSON view of a message or goal (`Value::Null` if it cannot be serialised).
fn view<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// `message.info.role`.
fn role(message: &Value) -> Option<&str> {
    message["info"]["role"].as_str()
}

/// `String(value ?? "")` of a string field.
fn string_of(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// `textFromZCodeMessageParts(message.parts)`.
fn text_of(message: &Value) -> String {
    message["parts"]
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .filter(|part| part["type"].as_str() == Some("text"))
                .filter_map(|part| part["text"].as_str())
                .collect::<String>()
        })
        .unwrap_or_default()
}

/// `getConversationMessageProjectionPolicy(message)`; `None` when the message does not read as
/// a projection message.
fn policy(message: &Value) -> Option<ConversationMessageProjectionPolicy> {
    serde_json::from_value::<ConversationProjectionMessage>(message.clone())
        .ok()
        .map(|projected| get_conversation_message_projection_policy(&projected))
}

/// `message.info.time.created`.
fn created(message: &Value) -> f64 {
    message["info"]["time"]["created"].as_f64().unwrap_or(0.0)
}

/// `message.info.messageId`.
fn message_id(message: &Value) -> &str {
    message["info"]["messageId"].as_str().unwrap_or("")
}

/// `text.trimStart()` with the JavaScript set of white space.
fn trim_start(text: &str) -> &str {
    text.trim_start_matches(zc_json::number::is_js_whitespace)
}

/// `text.trim()` with the JavaScript set of white space.
fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// Whether `text` is the goal continuation reminder.
pub fn is_zcode_goal_continuation_reminder_text(text: &str) -> bool {
    let normalized = trim_start(text);
    if normalized.starts_with(GOAL_CONTINUATION_REMINDER_PREFIX) {
        return true;
    }
    normalized.starts_with("<system-reminder>")
        && normalized.contains(GOAL_CONTINUATION_TEXT_MARKER)
}

fn is_goal_continuation_reminder_view(message: &Value) -> bool {
    role(message) == Some("user")
        && (message["info"]["source"].as_str() == Some("goal-continuation")
            || string_of(&message["info"]["metadata"]["source"]) == "goal-continuation"
            || is_zcode_goal_continuation_reminder_text(&text_of(message)))
}

/// Whether `message` is the goal continuation reminder.
pub fn is_zcode_goal_continuation_reminder_message(message: &ZCodeMessageWithParts) -> bool {
    is_goal_continuation_reminder_view(&view(message))
}

/// Whether `text` is the goal state reminder.
pub fn is_zcode_goal_state_reminder_text(text: &str) -> bool {
    let normalized = trim_start(text);
    normalized.starts_with("<system-reminder>") && normalized.contains(GOAL_STATE_TEXT_MARKER)
}

fn is_goal_model_only_reminder_view(message: &Value) -> bool {
    role(message) == Some("user")
        && (is_goal_continuation_reminder_view(message)
            || is_zcode_goal_state_reminder_text(&text_of(message)))
}

/// Whether `message` is a goal reminder only the model sees.
pub fn is_zcode_goal_model_only_reminder_message(message: &ZCodeMessageWithParts) -> bool {
    is_goal_model_only_reminder_view(&view(message))
}

fn is_model_only_synthetic_user_view(message: &Value) -> bool {
    if role(message) == Some("user")
        && (string_of(&message["info"]["source"]) == SUBAGENT_MESSAGE_SOURCE
            || string_of(&message["info"]["metadata"]["source"]) == SUBAGENT_MESSAGE_SOURCE
            || message["parts"].as_array().is_some_and(|parts| {
                parts.iter().any(|part| {
                    part["type"].as_str() == Some("text")
                        && string_of(&part["metadata"]["source"]) == SUBAGENT_MESSAGE_SOURCE
                })
            }))
    {
        return true;
    }
    matches!(
        policy(message),
        Some(
            ConversationMessageProjectionPolicy::ProviderContextOnly
                | ConversationMessageProjectionPolicy::HiddenSynthetic
        )
    )
}

/// Whether `message` is a synthetic user message only the model sees.
pub fn is_zcode_model_only_synthetic_user_message(message: &ZCodeMessageWithParts) -> bool {
    is_model_only_synthetic_user_view(&view(message))
}

fn is_compact_summary_view(message: &Value) -> bool {
    role(message) == Some("user")
        && message["parts"].as_array().is_some_and(|parts| {
            parts.iter().any(|part| {
                if part["type"].as_str() != Some("compaction") {
                    return false;
                }
                // The compact summary user message is the compressed model context, not a
                // user-visible input. The lifecycle part that really renders as a timeline
                // carries timelineStatus and is carried by an assistant message.
                !part["metadata"]["timelineStatus"].is_string()
            })
        })
}

/// Whether `message` is the user message holding a compact summary.
pub fn is_zcode_compact_summary_message(message: &ZCodeMessageWithParts) -> bool {
    is_compact_summary_view(&view(message))
}

/// The options of [`get_zcode_user_visible_messages`] (the goal is accepted and unused, as in
/// the TypeScript).
#[derive(Debug, Clone, Copy, Default)]
pub struct ZCodeUserVisibleMessagesOptions<'a> {
    /// The goal of the session.
    pub target: Option<&'a ZCodeSessionGoal>,
}

/// The messages a user sees.
pub fn get_zcode_user_visible_messages(
    messages: &[ZCodeMessageWithParts],
    _options: ZCodeUserVisibleMessagesOptions<'_>,
) -> Vec<ZCodeMessageWithParts> {
    let mut visible_messages = Vec::new();
    for message in messages {
        let json = view(message);
        if is_model_only_synthetic_user_view(&json) || is_compact_summary_view(&json) {
            // /goal continuations, background tasks, subagents, rewind notices and compact
            // summaries are context the runtime injects for the model to keep reasoning, not
            // real user queries; the visible projection must filter them, so that snapshot /
            // remote control restores do not render them as user bubbles on the right or take
            // timeline positions.
            continue;
        }
        visible_messages.push(message.clone());
    }
    visible_messages
}

/// The options of [`get_zcode_goal_iteration_by_assistant_message_id`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ZCodeGoalIterationOptions<'a> {
    /// The upper bound of the iteration (the verifier timeline).
    pub max_goal_iteration: Option<u64>,
    /// The goal of the session.
    pub target: Option<&'a ZCodeSessionGoal>,
}

/// The goal iteration of every assistant message, as (message id, iteration) pairs in the order
/// they were assigned.
pub fn get_zcode_goal_iteration_by_assistant_message_id(
    messages: &[ZCodeMessageWithParts],
    options: ZCodeGoalIterationOptions<'_>,
) -> Vec<(String, u64)> {
    let Some(target) = options.target else {
        return Vec::new();
    };
    let target = view(target);
    let target_created_at = target["createdAt"].as_f64().unwrap_or(0.0);

    let mut iteration_by_assistant_id: Vec<(String, u64)> = Vec::new();
    let mut sorted_messages: Vec<Value> = messages.iter().map(view).collect();
    sorted_messages.sort_by(compare_zcode_messages_by_created_time);
    let inactive_at = if target["status"].as_str() == Some("active") {
        None
    } else {
        target["updatedAt"].as_f64()
    };
    let mut current_iteration: u64 = 0;
    let mut pending_visible_goal_user_iteration = false;

    for message in &sorted_messages {
        if role(message) == Some("user") {
            if is_goal_continuation_reminder_view(message) {
                // The goal continuation boundary comes only from Continue /
                // source=goal-continuation; "Current session goal state" is a state hint
                // injected repeatedly within one turn and must not advance the iteration here.
                current_iteration += 1;
                pending_visible_goal_user_iteration = false;
                continue;
            }
            if is_visible_real_goal_user_message(message, target_created_at) {
                // The new protocol persists both the visible /goal input and the model-only
                // continuation. The visible input only adds the first boundary when an old
                // snapshot lacks the continuation; it must not count as a second round on top
                // of it.
                pending_visible_goal_user_iteration = true;
            }
            continue;
        }

        if role(message) != Some("assistant") {
            continue;
        }
        if inactive_at.is_some_and(|at| created(message) > at) {
            // A plain follow-up after the goal stopped / completed is still in the same session
            // and must not inherit the old goal round. Otherwise a restored snapshot treats the
            // follow-up reply as "iteration N" in the history area and it looks folded under
            // the old completion line.
            continue;
        }
        if pending_visible_goal_user_iteration {
            current_iteration += 1;
            pending_visible_goal_user_iteration = false;
        }
        if current_iteration == 0 && created(message) >= target_created_at {
            // In old sessions the goal creation input may have no visible `/goal` bubble or be
            // older than target.createdAt. The assistant after the first goal still belongs to
            // iteration 1, otherwise the history area falls back to plain "worked".
            current_iteration = 1;
        }
        if current_iteration > 0 {
            // The assistant message buckets only serve the history display and must not push
            // the goal round to a next round the verifier timeline has not confirmed; new
            // sessions pass maxGoalIteration and converge to the verifier bound.
            let bounded_iteration = match options.max_goal_iteration {
                Some(max) if max > 0 => current_iteration.min(max),
                _ => current_iteration,
            };
            let id = message_id(message).to_string();
            match iteration_by_assistant_id
                .iter_mut()
                .find(|(key, _)| *key == id)
            {
                Some(slot) => slot.1 = bounded_iteration,
                None => iteration_by_assistant_id.push((id, bounded_iteration)),
            }
        }
    }

    iteration_by_assistant_id
}

crate::wire_string_enum! {
    /// The state of a goal verification round.
    pub enum ZCodeGoalIterationStatus {
        /// Started.
        Started = "started",
        /// Completed.
        Completed = "completed",
        /// Failed closed.
        FailedClosed = "failed_closed",
        /// Cancelled.
        Cancelled = "cancelled",
    }
}

/// The verification of a goal verification round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ZCodeGoalIterationVerification {
    /// Whether it passed (`null` and absent are both `None`).
    pub passed: Option<bool>,
}

/// One item of the goal verification timeline (`ZCodeGoalIterationCountTimelineItem`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZCodeGoalIterationCountTimelineItem {
    /// The iteration.
    pub goal_iteration: Option<u64>,
    /// The state.
    pub status: ZCodeGoalIterationStatus,
    /// The verification.
    pub verification: Option<ZCodeGoalIterationVerification>,
}

/// The input of [`get_zcode_goal_active_iteration_count`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ZCodeGoalActiveIterationCountInput<'a> {
    /// The state of the goal.
    pub target_status: Option<&'a str>,
    /// The verification timeline.
    pub timeline: Option<&'a [ZCodeGoalIterationCountTimelineItem]>,
}

/// The iteration the active goal is in.
pub fn get_zcode_goal_active_iteration_count(input: ZCodeGoalActiveIterationCountInput<'_>) -> u64 {
    let target_status = match input.target_status {
        Some(status) if !status.is_empty() => status,
        _ => return 0,
    };
    let timeline = input.timeline.unwrap_or(&[]);
    let Some(latest) = timeline.last() else {
        return 1;
    };
    let latest_iteration = latest.goal_iteration.unwrap_or(timeline.len() as u64);
    if latest.status == ZCodeGoalIterationStatus::Started {
        return latest_iteration;
    }
    let passed = latest.verification.and_then(|v| v.passed) == Some(true);
    if (latest.status == ZCodeGoalIterationStatus::Completed && passed)
        || target_status == "complete"
    {
        return latest_iteration;
    }
    if target_status != "active" {
        // stop first turns the target to paused, then settles the running verifier as
        // cancelled. A target that is not active never continues by itself, so a cancelled or
        // failed verifier must not be projected as the next round.
        return latest_iteration;
    }
    latest_iteration + 1
}

fn compare_zcode_messages_by_created_time(left: &Value, right: &Value) -> std::cmp::Ordering {
    let diff = created(left) - created(right);
    if diff != 0.0 && !diff.is_nan() {
        return if diff < 0.0 {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        };
    }
    let options = CompareOptions::default();
    locale_compare(message_id(left), message_id(right), options)
}

fn is_visible_real_goal_user_message(message: &Value, target_created_at: f64) -> bool {
    if role(message) != Some("user")
        || policy(message) != Some(ConversationMessageProjectionPolicy::RealUserInput)
    {
        return false;
    }
    created(message) >= target_created_at - 30_000.0
}

/// The input of [`resolve_zcode_visible_session_title`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ZCodeVisibleSessionTitleInput<'a> {
    /// The stored title.
    pub title: Option<&'a str>,
    /// The messages.
    pub messages: &'a [ZCodeMessageWithParts],
    /// The goal of the session.
    pub target: Option<&'a ZCodeSessionGoal>,
    /// The title when nothing else gives one.
    pub fallback: Option<&'a str>,
}

/// The title a user sees: the stored title unless it is a goal reminder, else the first real
/// user text, else the goal objective (both cut to 80 UTF-16 units), else the fallback.
pub fn resolve_zcode_visible_session_title(input: ZCodeVisibleSessionTitleInput<'_>) -> String {
    let normalized_title = input.title.map(js_trim).unwrap_or("");
    if !normalized_title.is_empty()
        && !is_zcode_goal_continuation_reminder_text(normalized_title)
        && !is_zcode_goal_state_reminder_text(normalized_title)
    {
        return normalized_title.to_string();
    }

    let first_user = input.messages.iter().map(view).find(|message| {
        role(message) == Some("user")
            && policy(message) == Some(ConversationMessageProjectionPolicy::RealUserInput)
            && !is_goal_model_only_reminder_view(message)
    });
    let first_user_text = first_user.as_ref().map(text_of).unwrap_or_default();
    let first_user_text = js_trim(&first_user_text);
    if !first_user_text.is_empty() {
        return zc_json::utf16::slice(first_user_text, 0, 80);
    }

    let objective = input
        .target
        .map(view)
        .and_then(|target| target["objective"].as_str().map(str::to_string))
        .unwrap_or_default();
    let objective = js_trim(&objective);
    if !objective.is_empty() {
        return zc_json::utf16::slice(objective, 0, 80);
    }

    input.fallback.unwrap_or("New session").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_store_ordering::node_rows;

    /// A message id holds the id of its session, which a client can hand in: every character.
    #[test]
    fn messages_of_one_time_stand_in_the_order_of_node() {
        let message =
            |id: &str| serde_json::json!({"info": {"messageId": id, "time": {"created": 1}}});
        let asked = node_rows::judge(
            node_rows::DEFAULT,
            |_| true,
            |left, right| compare_zcode_messages_by_created_time(&message(left), &message(right)),
        );
        assert_eq!(asked, 2103);
    }

    #[test]
    fn reminder_texts_are_recognised() {
        assert!(is_zcode_goal_continuation_reminder_text(
            "  <system-reminder source=\"goal-continuation\">x"
        ));
        assert!(is_zcode_goal_continuation_reminder_text(
            "<system-reminder>Continue working toward the active session goal.</system-reminder>"
        ));
        assert!(!is_zcode_goal_continuation_reminder_text(
            "Continue working toward the active session goal."
        ));
        assert!(is_zcode_goal_state_reminder_text(
            "\n<system-reminder>Current session goal state: active"
        ));
        assert!(!is_zcode_goal_state_reminder_text(
            "Current session goal state"
        ));
    }

    fn item(
        goal_iteration: Option<u64>,
        status: ZCodeGoalIterationStatus,
        passed: Option<bool>,
    ) -> ZCodeGoalIterationCountTimelineItem {
        ZCodeGoalIterationCountTimelineItem {
            goal_iteration,
            status,
            verification: Some(ZCodeGoalIterationVerification { passed }),
        }
    }

    #[test]
    fn active_iteration_count_follows_the_timeline() {
        use ZCodeGoalIterationStatus as S;
        let count = |status: Option<&str>, timeline: &[ZCodeGoalIterationCountTimelineItem]| {
            get_zcode_goal_active_iteration_count(ZCodeGoalActiveIterationCountInput {
                target_status: status,
                timeline: Some(timeline),
            })
        };
        assert_eq!(count(None, &[]), 0);
        assert_eq!(count(Some(""), &[]), 0);
        assert_eq!(count(Some("active"), &[]), 1);
        assert_eq!(count(Some("active"), &[item(Some(2), S::Started, None)]), 2);
        assert_eq!(
            count(Some("active"), &[item(None, S::Completed, Some(true))]),
            1
        );
        assert_eq!(
            count(Some("active"), &[item(Some(3), S::Completed, Some(false))]),
            4
        );
        assert_eq!(
            count(Some("paused"), &[item(Some(3), S::Cancelled, None)]),
            3
        );
        assert_eq!(
            count(Some("complete"), &[item(Some(3), S::FailedClosed, None)]),
            3
        );
        assert_eq!(
            count(
                Some("active"),
                &[
                    item(None, S::Completed, None),
                    item(None, S::FailedClosed, None)
                ]
            ),
            3
        );
    }

    #[test]
    fn titles_fall_back_in_order() {
        let title = |title: Option<&str>, fallback: Option<&str>| {
            resolve_zcode_visible_session_title(ZCodeVisibleSessionTitleInput {
                title,
                messages: &[],
                target: None,
                fallback,
            })
        };
        assert_eq!(title(Some("  Fix it  "), None), "Fix it");
        assert_eq!(
            title(Some("<system-reminder>Current session goal state"), None),
            "New session"
        );
        assert_eq!(title(None, Some("Untitled")), "Untitled");
    }
}
