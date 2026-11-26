//! Port of `packages/shared/src/background-task-notifications.ts`: the `<task-notification>`
//! messages that report background task results.
//!
//! `Map<string, ...>` keyed by tool use id is an ordered list of `(tool use id, notification)`
//! pairs (a later notification for the same id replaces the earlier one in place); `unknown`
//! raw events are JSON values.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;

use crate::zcode_protocol_legacy_types::{
    ZCodeMessageInfo, ZCodeMessageWithParts, text_from_zcode_message_parts,
};
use crate::zcode_task_types_core::ZCodeToolCallUpdateStatus;

/// The fields of a task notification.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeBackgroundTaskNotificationInfo {
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The output file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_file: Option<String>,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// The task id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

/// A parsed notification and the tool use it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedZCodeBackgroundTaskNotification {
    /// The notification.
    pub notification: ZCodeBackgroundTaskNotificationInfo,
    /// The tool use id.
    pub tool_use_id: String,
}

/// Reads a `<task-notification>` text; `None` for other texts and notifications without a tool
/// use id.
pub fn parse_zcode_background_task_notification_text(
    text: Option<&str>,
) -> Option<ParsedZCodeBackgroundTaskNotification> {
    let trimmed = text?.trim_matches(is_js_whitespace);
    if !trimmed.starts_with("<task-notification>") {
        return None;
    }
    let tool_use_id = read_task_notification_tag(trimmed, "tool-use-id")?;
    Some(ParsedZCodeBackgroundTaskNotification {
        tool_use_id,
        notification: ZCodeBackgroundTaskNotificationInfo {
            error: read_task_notification_tag(trimmed, "error"),
            output_file: read_task_notification_tag(trimmed, "output-file"),
            result: read_task_notification_tag(trimmed, "result"),
            status: read_task_notification_tag(trimmed, "status"),
            summary: read_task_notification_tag(trimmed, "summary"),
            task_id: read_task_notification_tag(trimmed, "task-id"),
        },
    })
}

/// The notifications of the user messages, by tool use id.
pub fn collect_zcode_background_task_notifications_by_tool_use_id(
    messages: &[ZCodeMessageWithParts],
) -> Vec<(String, ZCodeBackgroundTaskNotificationInfo)> {
    let mut notifications: Vec<(String, ZCodeBackgroundTaskNotificationInfo)> = Vec::new();
    for message in messages {
        if !matches!(message.info, ZCodeMessageInfo::User(_)) {
            continue;
        }
        let text = text_from_zcode_message_parts(&message.parts);
        let Some(parsed) = parse_zcode_background_task_notification_text(Some(&text)) else {
            continue;
        };
        match notifications
            .iter_mut()
            .find(|(tool_use_id, _)| *tool_use_id == parsed.tool_use_id)
        {
            Some(entry) => entry.1 = parsed.notification,
            None => notifications.push((parsed.tool_use_id, parsed.notification)),
        }
    }
    notifications
}

/// The tool update status of a notification status: failed / lost fail; stopped / killed stop
/// (a stopped task must not fold into completed); anything else completes.
pub fn zcode_background_task_notification_tool_update_status(
    status: Option<&str>,
) -> ZCodeToolCallUpdateStatus {
    match status {
        Some("failed" | "lost") => ZCodeToolCallUpdateStatus::Failed,
        Some("stopped" | "killed") => ZCodeToolCallUpdateStatus::Stopped,
        _ => ZCodeToolCallUpdateStatus::Completed,
    }
}

/// Attaches the notification to a raw tool event as `_meta.zcode.taskNotification`.
pub fn attach_zcode_background_task_notification_to_raw(
    raw: &Value,
    notification: Option<&ZCodeBackgroundTaskNotificationInfo>,
) -> Value {
    let Some(notification) = notification else {
        return raw.clone();
    };
    let mut record = as_plain_record(Some(raw));
    let mut meta = as_plain_record(record.get("_meta"));
    let mut zcode = as_plain_record(meta.get("zcode"));
    zcode.insert(
        "taskNotification".to_owned(),
        serde_json::to_value(notification).unwrap_or(Value::Null),
    );
    meta.insert("zcode".to_owned(), Value::Object(zcode));
    record.insert("_meta".to_owned(), Value::Object(meta));
    Value::Object(record)
}

fn read_task_notification_tag(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = start + text[start..].find(&close)?;
    let value = text[start..end].trim_matches(is_js_whitespace);
    (!value.is_empty()).then(|| decode_task_notification_xml_text(value))
}

fn decode_task_notification_xml_text(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn as_plain_record(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // From test/backgroundTaskNotifications.test.ts.
    #[test]
    fn statuses_normalize() {
        let cases = [
            (Some("stopped"), ZCodeToolCallUpdateStatus::Stopped),
            (Some("killed"), ZCodeToolCallUpdateStatus::Stopped),
            (Some("completed"), ZCodeToolCallUpdateStatus::Completed),
            (Some("failed"), ZCodeToolCallUpdateStatus::Failed),
            (Some("lost"), ZCodeToolCallUpdateStatus::Failed),
            (Some("unexpected"), ZCodeToolCallUpdateStatus::Completed),
            (None, ZCodeToolCallUpdateStatus::Completed),
        ];
        for (status, expected) in cases {
            assert_eq!(
                zcode_background_task_notification_tool_update_status(status),
                expected
            );
        }
    }

    #[test]
    fn decodes_xml_entities_exactly_once() {
        let text = [
            "<task-notification>",
            "<task-id>agent_429</task-id>",
            "<tool-use-id>toolu_429</tool-use-id>",
            "<status>failed</status>",
            "<summary>Agent general-purpose task &quot;Review&quot; failed. 429 &amp; retry; literal &amp;amp; marker</summary>",
            "<error>429 &amp; retry; literal &amp;amp; marker</error>",
            "</task-notification>",
        ]
        .join("\n");
        let parsed = parse_zcode_background_task_notification_text(Some(&text)).expect("parsed");
        assert_eq!(parsed.tool_use_id, "toolu_429");
        assert_eq!(parsed.notification.task_id.as_deref(), Some("agent_429"));
        assert_eq!(parsed.notification.status.as_deref(), Some("failed"));
        assert_eq!(
            parsed.notification.summary.as_deref(),
            Some("Agent general-purpose task \"Review\" failed. 429 & retry; literal &amp; marker")
        );
        assert_eq!(
            parsed.notification.error.as_deref(),
            Some("429 & retry; literal &amp; marker")
        );
        assert_eq!(
            parse_zcode_background_task_notification_text(Some("hello")),
            None
        );
    }

    #[test]
    fn attaches_to_raw_events() {
        let notification = ZCodeBackgroundTaskNotificationInfo {
            status: Some("completed".to_owned()),
            ..ZCodeBackgroundTaskNotificationInfo::default()
        };
        let raw = json!({"a": 1, "_meta": {"other": true, "zcode": {"x": 2}}});
        assert_eq!(
            attach_zcode_background_task_notification_to_raw(&raw, Some(&notification)),
            json!({"a": 1, "_meta": {"other": true, "zcode": {"x": 2,
                "taskNotification": {"status": "completed"}}}})
        );
        assert_eq!(
            attach_zcode_background_task_notification_to_raw(&raw, None),
            raw
        );
    }
}
