//! Port of `packages/shared/src/conversationSelection.ts`: quoted conversation selections and the
//! prompt block that carries them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_schema::{Schema, array, object, string};

/// The longest text of one selection, in UTF-16 code units.
pub const CONVERSATION_SELECTION_MAX_TEXT_LENGTH: usize = 8_000;
/// The most selections one message can quote.
pub const CONVERSATION_SELECTION_MAX_COUNT: usize = 8;
/// The longest total text of all selections, in UTF-16 code units.
pub const CONVERSATION_SELECTION_MAX_TOTAL_LENGTH: usize = 16_000;

/// One quoted selection.
pub fn conversation_quote_schema() -> Schema {
    object([
        ("text", string().max(CONVERSATION_SELECTION_MAX_TEXT_LENGTH)),
        ("path", string().optional()),
        ("senderName", string().optional()),
        ("senderId", string().optional()),
        ("messageId", string().optional()),
        ("sentAt", string().datetime_offset().optional()),
    ])
}

/// The selections of one message, bounded in count and total length.
pub fn conversation_quotes_schema() -> Schema {
    array(conversation_quote_schema())
        .max(CONVERSATION_SELECTION_MAX_COUNT)
        .refine(
            |quotes| {
                let total: usize = quotes
                    .as_array()
                    .map(|quotes| {
                        quotes
                            .iter()
                            .map(|quote| {
                                zc_json::utf16::len(quote["text"].as_str().unwrap_or_default())
                            })
                            .sum()
                    })
                    .unwrap_or_default();
                total <= CONVERSATION_SELECTION_MAX_TOTAL_LENGTH
            },
            None,
        )
}

/// The type inferred from [`conversation_quote_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSelectionText {
    /// The quoted text.
    pub text: String,
    /// The file the text was selected from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The display name of the sender.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_name: Option<String>,
    /// The id of the sender.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_id: Option<String>,
    /// The id of the quoted message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// When the quoted message was sent (ISO date-time with offset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<String>,
}

/// Appends the selections to the visible content as a `userselect` block.
pub fn build_prompt_with_conversation_selections(
    visible_content: &str,
    references: &[ConversationSelectionText],
) -> String {
    if references.is_empty() {
        return visible_content.to_owned();
    }
    // File selections used to send only the body, so the model and the history lost the source
    // file; keep only the path and never send the internal identity fields.
    let items = references
        .iter()
        .map(|reference| {
            let mut item = Map::new();
            if let Some(path) = reference
                .path
                .as_deref()
                .filter(|path| !path.trim_matches(is_js_whitespace).is_empty())
            {
                item.insert("path".to_owned(), Value::String(path.to_owned()));
            }
            item.insert("text".to_owned(), Value::String(reference.text.clone()));
            Value::Object(item)
        })
        .collect();
    let block = [
        "# userselect:".to_owned(),
        "```userselect".to_owned(),
        zc_json::stringify::to_string(&Value::Array(items)),
        "```".to_owned(),
    ]
    .join("\n");
    if visible_content.is_empty() {
        block
    } else {
        format!("{visible_content}\n\n{block}")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn quotes() -> Value {
        json!([{
            "text": "original\n/stop",
            "senderName": "Ryan Bot",
            "senderId": "ou_bot",
            "messageId": "om_quote",
            "sentAt": "2026-09-09T10:32:44+08:00"
        }])
    }

    // From test/conversationQuotes.test.ts (the input intent case belongs to input_intent.rs).
    #[test]
    fn quotes_round_trip_with_provenance() {
        let parsed = conversation_quotes_schema()
            .parse(&quotes())
            .expect("valid quotes");
        let typed: Vec<ConversationSelectionText> =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(typed[0].sender_name.as_deref(), Some("Ryan Bot"));
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&quotes())
        );
    }

    #[test]
    fn rejects_oversized_text_and_invalid_timestamps() {
        let schema = conversation_quotes_schema();
        assert!(
            !schema
                .safe_parse(&json!([{"text": "x".repeat(8001)}]))
                .success
        );
        assert!(
            !schema
                .safe_parse(&json!([{"text": "x", "sentAt": "invalid"}]))
                .success
        );
        let three = json!([
            {"text": "x".repeat(6000)},
            {"text": "x".repeat(6000)},
            {"text": "x".repeat(6000)}
        ]);
        assert!(!schema.safe_parse(&three).success);
        let nine: Vec<Value> = (0..9).map(|_| json!({"text": "x"})).collect();
        assert!(!schema.safe_parse(&Value::Array(nine)).success);
    }

    #[test]
    fn builds_the_userselect_block() {
        let references = [
            ConversationSelectionText {
                text: "a \"quoted\" line".to_owned(),
                path: Some("src/main.rs".to_owned()),
                sender_name: Some("hidden".to_owned()),
                sender_id: None,
                message_id: None,
                sent_at: None,
            },
            ConversationSelectionText {
                text: "b".to_owned(),
                path: Some("  ".to_owned()),
                sender_name: None,
                sender_id: None,
                message_id: None,
                sent_at: None,
            },
        ];
        assert_eq!(build_prompt_with_conversation_selections("hi", &[]), "hi");
        assert_eq!(
            build_prompt_with_conversation_selections("hi", &references),
            "hi\n\n# userselect:\n```userselect\n[{\"path\":\"src/main.rs\",\"text\":\"a \\\"quoted\\\" line\"},{\"text\":\"b\"}]\n```"
        );
        assert!(
            build_prompt_with_conversation_selections("", &references[1..])
                .starts_with("# userselect:\n")
        );
    }
}
