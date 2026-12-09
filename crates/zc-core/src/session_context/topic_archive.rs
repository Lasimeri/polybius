//! Port of `apps/zcode-cli/packages/core/src/session-context/topic-archive.ts` (105 lines): the
//! topic strategy of ReadSessionContext over the archived bot group messages a session's user
//! messages carry.
//!
//! Deviations from one to one:
//! - The zod schemas are `zc_schema` schemas; a parsed record stays a JSON value (zod's output
//!   keys in schema order), so `JSON.stringify(record)` is `zc_json::stringify` of it.
//! - The thrown `Error` of a budget under 256 is a `ToolError` (`ToolExecutionFailed`, the
//!   handler's error kind) with the original's message.
//! - `toLocaleLowerCase` is `str::to_lowercase`; lengths and cuts count UTF-16 units.

use std::collections::HashMap;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_store_port::{MessageInfo, MessageWithParts};
use zc_contracts::tools::read_session_context::{
    ReadSessionContextInput, ReadSessionContextOutput, ReadSessionContextReference,
    ReadSessionContextSource, ReadSessionContextStatus, ReadSessionContextStrategy,
};
use zc_schema::{Schema, array, boolean, enum_, number, object, string};

use crate::context::utils::estimate_tokens;
use crate::tool::types::ToolError;

/// `recordSchema`.
fn record_schema() -> Schema {
    object([
        ("id", string()),
        ("chatId", string()),
        ("threadId", string()),
        ("text", string()),
        ("senderId", string()),
        ("senderType", enum_(&["user", "app"])),
        ("createdAt", number()),
    ])
}

/// `sourceSchema`.
fn source_schema() -> Schema {
    object([
        ("botId", string()),
        ("chatId", string()),
        ("threadId", string()),
        (
            "topicContext",
            object([("messages", array(record_schema())), ("hasGap", boolean())]),
        ),
    ])
}

fn text_of<'v>(value: &'v Value, key: &str) -> &'v str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// `readTopicArchive(messages, query)`: the original text is read only from the trusted input
/// facts the runtime saved; neither a message body nor a summary widens the search.
pub fn read_topic_archive(
    messages: &[MessageWithParts],
    query: &ReadSessionContextInput,
) -> Result<ReadSessionContextOutput, ToolError> {
    let schema = source_schema();
    let sources: Vec<Value> = messages
        .iter()
        .filter_map(|message| {
            let MessageInfo::User(info) = &message.info else {
                return None;
            };
            if info.synthetic == Some(true) {
                return None;
            }
            // The new protocol guarantees only the canonical input fact; when it exists the same
            // message's old field is not a fallback, so an old background cannot override a new
            // record.
            let metadata = info.metadata.as_ref();
            let intent = match metadata {
                Some(metadata) if metadata.contains_key("conversationInputIntent") => {
                    metadata.get("conversationInputIntent")
                }
                _ => metadata.and_then(|metadata| metadata.get("inputIntent")),
            };
            let candidate = intent
                .filter(|intent| intent.is_object() || intent.is_array())
                .and_then(|intent| intent.get("botGroupSource"));
            schema.parse_opt(candidate).ok().flatten()
        })
        .collect();
    let scope = sources.last();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();
    let mut records: Vec<Value> = Vec::new();
    let mut has_gap = false;
    for source in &sources {
        let Some(scope) = scope else {
            continue;
        };
        if text_of(source, "botId") != text_of(scope, "botId")
            || text_of(source, "chatId") != text_of(scope, "chatId")
            || text_of(source, "threadId") != text_of(scope, "threadId")
        {
            continue;
        }
        let topic_context = &source["topicContext"];
        has_gap = has_gap || topic_context["hasGap"].as_bool() == Some(true);
        for record in topic_context["messages"].as_array().into_iter().flatten() {
            if text_of(record, "chatId") == text_of(scope, "chatId")
                && text_of(record, "threadId") == text_of(scope, "threadId")
                && text_of(record, "senderType") == "user"
            {
                let id = text_of(record, "id").to_string();
                match index_by_id.get(&id) {
                    Some(&index) => records[index] = record.clone(),
                    None => {
                        index_by_id.insert(id, records.len());
                        records.push(record.clone());
                    }
                }
            }
        }
    }
    let needle = query.query.to_lowercase();
    let matches: Vec<&Value> = records
        .iter()
        .filter(|record| {
            text_of(record, "id") == query.query
                || text_of(record, "text").to_lowercase().contains(&needle)
        })
        .collect();
    let offset = query.cursor.unwrap_or(0).max(0) as usize;
    let budget = query.max_tokens.unwrap_or(6000).min(12000);
    if budget < 256 {
        return Err(Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "Topic retrieval budget must be at least 256 tokens",
            Some(CreateCoreErrorOptions {
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    }
    let mut selected: Vec<Value> = Vec::new();
    let mut consumed: i64 = 0;
    let mut clipped = false;
    let window_end = matches.len().min(offset.saturating_add(20));
    for record in matches.get(offset..window_end).unwrap_or_default() {
        let cost = estimate_tokens(&zc_json::stringify::to_string(record)) as i64;
        if consumed + cost > budget - 100 {
            if !selected.is_empty() {
                break;
            }
            // An over-long single record keeps a recognizable preview and declares the cut; it
            // must not pass for the whole original.
            let mut units: Vec<u16> = text_of(record, "text").encode_utf16().collect();
            let with_text = |units: &[u16]| {
                let mut copy = (*record).clone();
                copy["text"] = Value::String(String::from_utf16_lossy(units));
                copy
            };
            while estimate_tokens(&zc_json::stringify::to_string(&with_text(&units))) as i64
                > budget - 100
                && !units.is_empty()
            {
                let keep = (units.len() as f64 * 0.8).floor() as usize;
                units.truncate(keep);
            }
            selected.push(with_text(&units));
            clipped = true;
            break;
        }
        selected.push((*record).clone());
        consumed += cost;
    }
    let next = offset + selected.len();
    let mut content = Map::new();
    content.insert(
        "coverage".into(),
        Value::String("Previously archived messages only; unread history is not available.".into()),
    );
    content.insert("records".into(), Value::Array(selected.clone()));
    Ok(ReadSessionContextOutput {
        status: if scope.is_some() {
            ReadSessionContextStatus::Success
        } else {
            ReadSessionContextStatus::NotFound
        },
        session_id: query.session_id.clone(),
        title: None,
        directory: None,
        path: None,
        strategy: ReadSessionContextStrategy::Topic,
        query: query.query.clone(),
        source: ReadSessionContextSource::Local,
        content: zc_json::stringify::to_string(&Value::Object(content)),
        message_count: records.len() as i64,
        selected_message_count: Some(selected.len() as i64),
        truncated: has_gap || clipped || next < matches.len(),
        error: None,
        next_cursor: (next < matches.len()).then_some(next as i64),
        references: Some(
            selected
                .iter()
                .map(|record| ReadSessionContextReference {
                    message_id: text_of(record, "id").to_string(),
                    part_id: None,
                    index: None,
                    role: None,
                    reason: None,
                })
                .collect(),
        ),
    })
}

#[cfg(test)]
mod tests {
    //! Expected values pinned by `lanes/t8/step25_probe.ts` against the original; the inputs
    //! are built by the same helpers as the probe's.
    use super::*;
    use serde_json::json;

    fn fnv(text: &str) -> u32 {
        text.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        })
    }

    fn rec(id: &str, text: &str, extra: Value) -> Value {
        let mut value = json!({"chatId": "c1", "createdAt": 5, "id": id, "senderId": "u",
            "senderType": "user", "text": text, "threadId": "t1"});
        for (key, field) in extra.as_object().into_iter().flatten() {
            value[key] = field.clone();
        }
        value
    }

    fn src(messages: Vec<Value>, has_gap: bool, extra: Value) -> Value {
        let mut value = json!({"botId": "b", "chatId": "c1", "threadId": "t1",
            "topicContext": {"hasGap": has_gap, "messages": messages}});
        for (key, field) in extra.as_object().into_iter().flatten() {
            value[key] = field.clone();
        }
        value
    }

    fn msg(id: &str, metadata: Option<Value>, synthetic: bool) -> MessageWithParts {
        let mut info = json!({"agent": "a", "id": id, "role": "user", "sessionID": "s",
            "time": {"created": 1}});
        if let Some(metadata) = metadata {
            info["metadata"] = metadata;
        }
        if synthetic {
            info["synthetic"] = json!(true);
        }
        serde_json::from_value(json!({"info": info, "parts": []})).expect("message")
    }

    fn q(query: &str, cursor: Option<i64>, max_tokens: Option<i64>) -> ReadSessionContextInput {
        let mut value = json!({"query": query, "sessionId": "s", "strategy": "topic"});
        if let Some(cursor) = cursor {
            value["cursor"] = json!(cursor);
        }
        if let Some(max_tokens) = max_tokens {
            value["maxTokens"] = json!(max_tokens);
        }
        serde_json::from_value(value).expect("query")
    }

    fn none() -> Value {
        json!({})
    }

    fn messages() -> Vec<MessageWithParts> {
        vec![
            msg(
                "m1",
                Some(json!({"inputIntent": {"botGroupSource": src(vec![
                    rec("r1", "Alpha beta", none()),
                    rec("r2", "gamma", json!({"senderType": "app"})),
                    rec("r3", "other chat", json!({"chatId": "c2"})),
                ], false, none())}})),
                false,
            ),
            msg(
                "m2",
                Some(json!({
                    "conversationInputIntent": {"botGroupSource": src(vec![
                        rec("r1", "Alpha beta v2", json!({"extraKey": 1})),
                        rec("r4", "Delta ALPHA", none()),
                    ], true, none())},
                    "inputIntent": {"botGroupSource": src(vec![rec("x9", "ignored", none())],
                        false, none())},
                })),
                false,
            ),
            msg(
                "m3",
                Some(json!({"conversationInputIntent": null,
                    "inputIntent": {"botGroupSource": src(vec![rec("x8", "ignored too", none())],
                        false, none())}})),
                false,
            ),
            msg(
                "m4",
                Some(json!({"inputIntent": {"botGroupSource": src(
                    vec![rec("r5", "alpha other bot", none())], false, json!({"botId": "b2"}))}})),
                true,
            ),
            msg(
                "m5",
                Some(json!({"inputIntent": {"botGroupSource": {"botId": "b"}}})),
                false,
            ),
        ]
    }

    /// (status, messageCount, selected, truncated, nextCursor, contentFnv, contentLen, refs).
    type Shape = (
        &'static str,
        i64,
        i64,
        bool,
        Option<i64>,
        u32,
        usize,
        String,
    );

    fn shape(output: &ReadSessionContextOutput) -> Shape {
        (
            match output.status {
                ReadSessionContextStatus::Success => "success",
                ReadSessionContextStatus::NotFound => "not_found",
                ReadSessionContextStatus::Failed => "failed",
            },
            output.message_count,
            output.selected_message_count.unwrap_or(-1),
            output.truncated,
            output.next_cursor,
            fnv(&output.content),
            output.content.encode_utf16().count(),
            output
                .references
                .iter()
                .flatten()
                .map(|reference| reference.message_id.as_str())
                .collect::<Vec<_>>()
                .join(","),
        )
    }

    fn keys(prefix: &str, range: std::ops::Range<usize>) -> String {
        range
            .map(|index| format!("{prefix}{index}"))
            .collect::<Vec<_>>()
            .join(",")
    }

    #[test]
    fn read_topic_archive_matches_the_original() {
        let messages = messages();
        let alpha = read_topic_archive(&messages, &q("alpha", None, None)).expect("alpha");
        assert_eq!(
            alpha.content,
            r#"{"coverage":"Previously archived messages only; unread history is not available.","records":[{"id":"r1","chatId":"c1","threadId":"t1","text":"Alpha beta v2","senderId":"u","senderType":"user","createdAt":5},{"id":"r4","chatId":"c1","threadId":"t1","text":"Delta ALPHA","senderId":"u","senderType":"user","createdAt":5}]}"#
        );
        assert_eq!(
            shape(&alpha),
            (
                "success",
                2,
                2,
                true,
                None,
                3_122_902_694,
                320,
                "r1,r4".into()
            )
        );
        let by_id = read_topic_archive(&messages, &q("r4", None, None)).expect("by id");
        assert_eq!(
            shape(&by_id),
            ("success", 2, 1, true, None, 3_456_345_041, 206, "r4".into())
        );
        let empty =
            read_topic_archive(&[msg("e1", None, false)], &q("alpha", None, None)).expect("none");
        assert_eq!(
            shape(&empty),
            (
                "not_found",
                0,
                0,
                false,
                None,
                2_317_439_187,
                95,
                String::new()
            )
        );

        let big: Vec<Value> = (0..30)
            .map(|index| rec(&format!("k{index}"), &format!("alpha item {index}"), none()))
            .collect();
        let big_messages = vec![msg(
            "n1",
            Some(json!({"inputIntent": {"botGroupSource": src(big, false, none())}})),
            false,
        )];
        let page1 = read_topic_archive(&big_messages, &q("alpha", None, None)).expect("page1");
        assert_eq!(
            shape(&page1),
            (
                "success",
                30,
                20,
                true,
                Some(20),
                1_190_351_023,
                2374,
                keys("k", 0..20)
            )
        );
        let page2 = read_topic_archive(&big_messages, &q("alpha", Some(20), None)).expect("page2");
        assert_eq!(
            shape(&page2),
            (
                "success",
                30,
                10,
                false,
                None,
                1_894_237_059,
                1244,
                keys("k", 20..30)
            )
        );
        let small = read_topic_archive(&big_messages, &q("alpha", None, Some(300))).expect("small");
        assert_eq!(
            shape(&small),
            (
                "success",
                30,
                5,
                true,
                Some(5),
                2_612_557_623,
                659,
                keys("k", 0..5)
            )
        );
        let huge_messages = vec![msg(
            "h1",
            Some(json!({"inputIntent": {"botGroupSource": src(
                vec![rec("h", &format!("alpha {}", "z".repeat(3000)), none())], false, none())}})),
            false,
        )];
        let huge = read_topic_archive(&huge_messages, &q("alpha", None, Some(400))).expect("huge");
        assert_eq!(
            shape(&huge),
            ("success", 1, 1, true, None, 4_004_365_433, 981, "h".into())
        );
        let error =
            read_topic_archive(&messages, &q("alpha", None, Some(255))).expect_err("budget");
        assert_eq!(
            error.message,
            "Topic retrieval budget must be at least 256 tokens"
        );
    }
}
