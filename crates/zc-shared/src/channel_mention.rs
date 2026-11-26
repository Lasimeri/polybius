//! Port of `packages/shared/src/channel-mention.ts`: mentions in bot channel content and the
//! reply protocol of the channel reply tool.
//!
//! The unnamed member objects get names: `ChannelTextPart`, `ChannelReplyMentionPart`,
//! `ChannelReplyMentionNamePart`, `ChannelDeliveryResult`, `ChannelMentionUnresolved`,
//! `ChannelMentionCandidate`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;
use zc_schema::Schema;
use zc_schema::schema::{array, boolean, enum_, literal, object, string, union};

use crate::errors::SharedError;
use crate::zcode_protocol::trace::{ZCodeProtocolTrace, zcode_protocol_trace_schema};
use crate::zcode_task_types_core::{literal_tag, tagged_union};

/// A mention of a channel member.
pub fn channel_mention_schema() -> Schema {
    object([
        ("type", literal("channelMention")),
        ("refId", string().min(1).max(200)),
        ("name", string().min(1).max(200)),
        ("channel", enum_(&["feishu", "lark"])),
        (
            "targetId",
            string().max(128).regex(
                JsRegex::new("^ou_[a-zA-Z0-9_-]+$", "u").expect("the open id pattern is valid"),
            ),
        ),
        ("idType", literal("open_id")),
        ("entityType", enum_(&["user", "bot", "unknown"])),
    ])
    .strict()
}

/// A text part or a mention.
pub fn channel_content_part_schema() -> Schema {
    union(vec![
        object([("type", literal("text")), ("text", string().max(100_000))]).strict(),
        channel_mention_schema(),
    ])
}

/// At most 200 content parts.
pub fn channel_content_parts_schema() -> Schema {
    array(channel_content_part_schema()).max(200)
}

/// The parts of a reply the model writes: text, a known mention reference, or a name the host
/// still has to resolve.
pub fn channel_reply_parts_schema() -> Schema {
    array(union(vec![
        object([("type", literal("text")), ("text", string().max(2000))]).strict(),
        object([
            ("type", literal("mention")),
            ("refId", string().min(1).max(200)),
        ])
        .strict(),
        object([
            ("type", literal("mentionName")),
            ("name", string().trim().min(1).max(200)),
            ("candidateRef", string().min(1).max(200).optional()),
        ])
        .strict(),
    ]))
    .min(1)
    .max(50)
}

/// The schema of [`ChannelReplyRequest`].
pub fn channel_reply_request_schema() -> Schema {
    object([
        ("taskId", string().min(1)),
        ("inputId", string().min(1)),
        ("authorizationId", string().min(1).optional()),
        ("toolCallId", string().min(1)),
        ("parts", channel_reply_parts_schema()),
    ])
    .strict()
}

fn channel_delivery_result_schema() -> Schema {
    object([
        (
            "status",
            enum_(&["sent", "failed", "unknown", "invalidated"]),
        ),
        ("deliveryId", string()),
        ("providerMessageId", string().optional()),
        ("error", string().optional()),
    ])
    .strict()
}

/// The answer when mention names could not be resolved.
pub fn channel_mention_clarification_schema() -> Schema {
    object([
        ("status", literal("needs_clarification")),
        (
            "unresolved",
            array(
                object([
                    ("name", string().max(200)),
                    (
                        "reason",
                        enum_(&["ambiguous", "not_found", "unavailable", "selection_expired"]),
                    ),
                    (
                        "candidates",
                        array(
                            object([
                                ("ref", string().max(200)),
                                ("name", string().max(200)),
                                ("label", string().max(250)),
                                ("kind", enum_(&["user", "bot", "unknown"])),
                            ])
                            .strict(),
                        )
                        .max(10),
                    ),
                    ("truncated", boolean()),
                ])
                .strict(),
            )
            .min(1)
            .max(50),
        ),
    ])
    .strict()
}

/// The schema of [`ChannelReplyResult`].
pub fn channel_reply_result_schema() -> Schema {
    union(vec![
        channel_delivery_result_schema(),
        channel_mention_clarification_schema(),
    ])
}

/// [`channel_reply_request_schema`] plus what the host adds.
pub fn channel_reply_host_request_schema() -> Schema {
    channel_reply_request_schema()
        .extend([
            ("trace", zcode_protocol_trace_schema().optional()),
            ("workspacePath", string().min(1)),
            ("workspaceIdentity", string().optional()),
            ("remoteSessionId", string().optional()),
        ])
        .strict()
}

literal_tag!(
    /// The tag of [`ChannelTextPart`].
    ChannelTextPartType => "text"
);
literal_tag!(
    /// The tag of [`ChannelMention`].
    ChannelMentionType => "channelMention"
);
literal_tag!(
    /// The id type of a mention target.
    ChannelMentionIdType => "open_id"
);
literal_tag!(
    /// The tag of [`ChannelReplyMentionPart`].
    ChannelReplyMentionPartType => "mention"
);
literal_tag!(
    /// The tag of [`ChannelReplyMentionNamePart`].
    ChannelReplyMentionNamePartType => "mentionName"
);
literal_tag!(
    /// The status of [`ChannelMentionClarification`].
    ChannelMentionClarificationStatus => "needs_clarification"
);

/// A text part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelTextPart {
    /// Always `"text"`.
    #[serde(rename = "type")]
    pub type_: ChannelTextPartType,
    /// The text.
    pub text: String,
}

/// The bot channel of a mention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelMentionChannel {
    /// `"feishu"`
    Feishu,
    /// `"lark"`
    Lark,
}

/// What a mentioned member is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelMentionEntityType {
    /// `"user"`
    User,
    /// `"bot"`
    Bot,
    /// `"unknown"`
    Unknown,
}

/// The type of [`channel_mention_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelMention {
    /// Always `"channelMention"`.
    #[serde(rename = "type")]
    pub type_: ChannelMentionType,
    /// The reference the model uses.
    pub ref_id: String,
    /// The display name.
    pub name: String,
    /// The channel.
    pub channel: ChannelMentionChannel,
    /// The platform open id (`ou_...`).
    pub target_id: String,
    /// Always `"open_id"`.
    pub id_type: ChannelMentionIdType,
    /// What the member is.
    pub entity_type: ChannelMentionEntityType,
}

tagged_union!(
    /// The type of [`channel_content_part_schema`].
    pub enum ChannelContentPart("type") {
        /// Text.
        Text(ChannelTextPart) = "text",
        /// A mention.
        ChannelMention(ChannelMention) = "channelMention",
    }
);

/// A mention by reference in a reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelReplyMentionPart {
    /// Always `"mention"`.
    #[serde(rename = "type")]
    pub type_: ChannelReplyMentionPartType,
    /// The mention reference from the session input.
    pub ref_id: String,
}

/// A mention by name the host still has to resolve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelReplyMentionNamePart {
    /// Always `"mentionName"`.
    #[serde(rename = "type")]
    pub type_: ChannelReplyMentionNamePartType,
    /// The name.
    pub name: String,
    /// A candidate reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_ref: Option<String>,
}

tagged_union!(
    /// One element of [`channel_reply_parts_schema`].
    pub enum ChannelReplyPart("type") {
        /// Text.
        Text(ChannelTextPart) = "text",
        /// A mention by reference.
        Mention(ChannelReplyMentionPart) = "mention",
        /// A mention by name.
        MentionName(ChannelReplyMentionNamePart) = "mentionName",
    }
);

/// The type of [`channel_reply_request_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelReplyRequest {
    /// The task.
    pub task_id: String,
    /// The input being answered.
    pub input_id: String,
    /// The authorization of the reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_id: Option<String>,
    /// The tool call that sends the reply.
    pub tool_call_id: String,
    /// The reply parts.
    pub parts: Vec<ChannelReplyPart>,
}

/// The delivery state of a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelDeliveryStatus {
    /// `"sent"`
    Sent,
    /// `"failed"`
    Failed,
    /// `"unknown"`
    Unknown,
    /// `"invalidated"`
    Invalidated,
}

/// The delivery result of a reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelDeliveryResult {
    /// The delivery state.
    pub status: ChannelDeliveryStatus,
    /// The delivery id.
    pub delivery_id: String,
    /// The message id on the platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_message_id: Option<String>,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Why a mention name was not resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelMentionUnresolvedReason {
    /// `"ambiguous"`
    Ambiguous,
    /// `"not_found"`
    NotFound,
    /// `"unavailable"`
    Unavailable,
    /// `"selection_expired"`
    SelectionExpired,
}

/// A candidate for an unresolved name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelMentionCandidate {
    /// The candidate reference.
    #[serde(rename = "ref")]
    pub ref_: String,
    /// The name.
    pub name: String,
    /// The label shown.
    pub label: String,
    /// What the member is.
    pub kind: ChannelMentionEntityType,
}

/// One unresolved name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelMentionUnresolved {
    /// The name.
    pub name: String,
    /// Why it was not resolved.
    pub reason: ChannelMentionUnresolvedReason,
    /// At most ten candidates.
    pub candidates: Vec<ChannelMentionCandidate>,
    /// Whether candidates were left out.
    pub truncated: bool,
}

/// The type of [`channel_mention_clarification_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelMentionClarification {
    /// Always `"needs_clarification"`.
    pub status: ChannelMentionClarificationStatus,
    /// The unresolved names.
    pub unresolved: Vec<ChannelMentionUnresolved>,
}

tagged_union!(
    /// The type of [`channel_reply_result_schema`].
    pub enum ChannelReplyResult("status") {
        /// Names need clarification.
        Clarification(ChannelMentionClarification) = "needs_clarification",
    }
    else
    /// A delivery result.
    Delivery(ChannelDeliveryResult)
);

/// The type of [`channel_reply_host_request_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelReplyHostRequest {
    /// The task.
    pub task_id: String,
    /// The input being answered.
    pub input_id: String,
    /// The authorization of the reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_id: Option<String>,
    /// The tool call that sends the reply.
    pub tool_call_id: String,
    /// The reply parts.
    pub parts: Vec<ChannelReplyPart>,
    /// The trace context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<ZCodeProtocolTrace>,
    /// The workspace.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
}

/// The plain text of content parts (mentions as `@name`).
pub fn channel_content_text(parts: &[ChannelContentPart]) -> String {
    parts
        .iter()
        .map(|part| match part {
            ChannelContentPart::Text(text) => text.text.clone(),
            ChannelContentPart::ChannelMention(mention) => format!("@{}", mention.name),
        })
        .collect()
}

fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("channel parts hold only strings and always serialize")
}

/// Resolves references only from session input the host has verified; the model must never
/// supply platform ids directly.
pub fn resolve_channel_reply_parts(
    parts: &[ChannelReplyPart],
    source: &[ChannelContentPart],
) -> Result<Vec<ChannelContentPart>, SharedError> {
    let mut targets: HashMap<String, (ChannelMention, String)> = HashMap::new();
    for part in source {
        let ChannelContentPart::ChannelMention(mention) = part else {
            continue;
        };
        let parsed = channel_mention_schema().parse(&to_value(mention))?;
        let text = zc_json::stringify::to_string(&parsed);
        let target: ChannelMention = zc_schema::typed::from_value(parsed)?;
        if let Some((_, previous)) = targets.get(&target.ref_id)
            && *previous != text
        {
            return Err(SharedError::message(
                "Conflicting channel mention reference",
            ));
        }
        targets.insert(target.ref_id.clone(), (target, text));
    }
    channel_reply_parts_schema().parse(&to_value(&parts))?;
    let mut resolved = Vec::with_capacity(parts.len());
    for part in parts {
        match part {
            ChannelReplyPart::Text(text) => resolved.push(ChannelContentPart::Text(text.clone())),
            ChannelReplyPart::MentionName(_) => {
                return Err(SharedError::message(
                    "Channel mention name must be resolved by Host",
                ));
            }
            ChannelReplyPart::Mention(mention) => {
                let Some((target, _)) = targets.get(&mention.ref_id) else {
                    return Err(SharedError::message("Unknown channel mention reference"));
                };
                resolved.push(ChannelContentPart::ChannelMention(target.clone()));
            }
        }
    }
    let text = channel_content_text(&resolved);
    if text.trim_matches(is_js_whitespace).is_empty() || zc_json::utf16::len(&text) > 2000 {
        return Err(SharedError::message(
            "Channel reply must contain 1\u{2013}2000 characters",
        ));
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn mention(ref_id: &str, name: &str) -> ChannelContentPart {
        serde_json::from_value(json!({
            "type": "channelMention", "refId": ref_id, "name": name, "channel": "feishu",
            "targetId": "ou_abc123", "idType": "open_id", "entityType": "user"
        }))
        .expect("deserializes")
    }

    fn reply(value: Value) -> Vec<ChannelReplyPart> {
        serde_json::from_value(value).expect("deserializes")
    }

    #[test]
    fn content_text_and_round_trip() {
        let parts = vec![
            serde_json::from_value(json!({"type": "text", "text": "hi "})).expect("text"),
            mention("m1", "Ann"),
        ];
        assert_eq!(channel_content_text(&parts), "hi @Ann");
        let value = to_value(&parts);
        assert_eq!(
            channel_content_parts_schema()
                .parse(&value)
                .expect("accepted"),
            value
        );
    }

    #[test]
    fn resolves_known_references_only() {
        let source = vec![mention("m1", "Ann")];
        let resolved = resolve_channel_reply_parts(
            &reply(json!([{"type": "text", "text": "ping "}, {"type": "mention", "refId": "m1"}])),
            &source,
        )
        .expect("resolved");
        assert_eq!(channel_content_text(&resolved), "ping @Ann");
        let error = resolve_channel_reply_parts(
            &reply(json!([{"type": "mention", "refId": "m2"}])),
            &source,
        )
        .expect_err("unknown");
        assert_eq!(error.to_string(), "Unknown channel mention reference");
        let error = resolve_channel_reply_parts(
            &reply(json!([{"type": "mentionName", "name": "Ann"}])),
            &source,
        )
        .expect_err("name");
        assert_eq!(
            error.to_string(),
            "Channel mention name must be resolved by Host"
        );
        let error =
            resolve_channel_reply_parts(&reply(json!([{"type": "text", "text": "  "}])), &source)
                .expect_err("blank");
        assert_eq!(
            error.to_string(),
            "Channel reply must contain 1\u{2013}2000 characters"
        );
        let conflicting = vec![mention("m1", "Ann"), mention("m1", "Bob")];
        let error = resolve_channel_reply_parts(
            &reply(json!([{"type": "text", "text": "x"}])),
            &conflicting,
        )
        .expect_err("conflict");
        assert_eq!(error.to_string(), "Conflicting channel mention reference");
    }

    #[test]
    fn reply_result_union_dispatches_on_status() {
        let delivered: ChannelReplyResult =
            serde_json::from_value(json!({"status": "sent", "deliveryId": "d1"}))
                .expect("deserializes");
        assert!(matches!(delivered, ChannelReplyResult::Delivery(_)));
        let clarification = json!({"status": "needs_clarification", "unresolved": [
            {"name": "Ann", "reason": "ambiguous", "truncated": false, "candidates": [
                {"ref": "c1", "name": "Ann", "label": "Ann (Sales)", "kind": "user"}]}]});
        assert!(
            channel_reply_result_schema()
                .safe_parse(&clarification)
                .success
        );
        let typed: ChannelReplyResult =
            serde_json::from_value(clarification).expect("deserializes");
        assert!(matches!(typed, ChannelReplyResult::Clarification(_)));
    }

    #[test]
    fn host_request_extends_the_request() {
        let value = json!({
            "taskId": "t", "inputId": "i", "toolCallId": "c",
            "parts": [{"type": "text", "text": "x"}], "workspacePath": "/w"
        });
        let parsed = channel_reply_host_request_schema()
            .parse(&value)
            .expect("accepted");
        let typed: ChannelReplyHostRequest =
            zc_schema::typed::from_value(parsed).expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        let mut extra = value;
        extra["other"] = json!(1);
        assert!(
            !channel_reply_host_request_schema()
                .safe_parse(&extra)
                .success
        );
    }
}
