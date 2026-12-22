//! Port of `apps/zcode-cli/packages/adapters/src/model/openai-responses-json-compat.ts` (103
//! lines): a `fetch` wrapper that repairs non-streaming OpenAI Responses JSON bodies of
//! Responses-compatible services (a message without `id`, an `output_text` without
//! `annotations`) before the AI SDK validates them.
//!
//! Difference from the TypeScript: `response.clone().text()` is a full read of the body; when
//! nothing is rewritten the response goes on with the bytes read (`BytesBody`).

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{BytesBody, Fetch, FetchRequest, FetchResponse, SharedFetch};
use zc_contracts::events::session_events::random_uuid;
use zc_rt::CancelToken;

struct OpenAIResponsesJsonCompatFetch {
    base_fetch: SharedFetch,
}

impl Fetch for OpenAIResponsesJsonCompatFetch {
    fn fetch(&self, request: FetchRequest, cancel: &CancelToken) -> Result<FetchResponse, AiError> {
        let mut response = self.base_fetch.fetch(request, cancel)?;
        if !response.ok() || is_event_stream(&response) {
            return Ok(response);
        }
        let bytes = response.read_all(usize::MAX, cancel)?;
        let normalized = parse_json_object(&bytes)
            .and_then(|body| normalize_openai_responses_json(&Value::Object(body)));
        let Some(normalized) = normalized else {
            response.body = Box::new(BytesBody::new(bytes));
            return Ok(response);
        };
        response.headers.remove("content-length");
        response.headers.remove("content-encoding");
        response.body = Box::new(BytesBody::new(
            zc_json::stringify::to_string(&Value::Object(normalized)).into_bytes(),
        ));
        Ok(response)
    }
}

/// `createOpenAIResponsesJsonCompatFetch`.
pub fn create_openai_responses_json_compat_fetch(base_fetch: SharedFetch) -> SharedFetch {
    Arc::new(OpenAIResponsesJsonCompatFetch { base_fetch })
}

/// `normalizeOpenAIResponsesJson`: the repaired body, or `None` when nothing changed.
pub fn normalize_openai_responses_json(value: &Value) -> Option<Map<String, Value>> {
    let response = as_record(value)?;
    let Some(Value::Array(items)) = response.get("output") else {
        return None;
    };
    let response_id = response
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty());
    let mut changed = false;
    let output: Vec<Value> = items
        .iter()
        .map(|item| {
            let Some(message) = as_record(item)
                .filter(|m| m.get("type").and_then(Value::as_str) == Some("message"))
            else {
                return item.clone();
            };
            let mut normalized_message = message.clone();
            if !message.contains_key("id")
                && let Some(_) = response_id
            {
                // Some Responses-compatible services leave message.id out of a non-streaming
                // compact response, and the AI SDK rejects the whole HTTP 200 response before
                // reading its text.
                normalized_message.insert("id".into(), json!(format!("msg_{}", random_uuid())));
                changed = true;
            }
            let Some(Value::Array(content)) = message.get("content") else {
                return Value::Object(normalized_message);
            };
            let mut content_changed = false;
            let content: Vec<Value> = content
                .iter()
                .map(|item_content| match as_record(item_content) {
                    Some(output_text)
                        if output_text.get("type").and_then(Value::as_str)
                            == Some("output_text")
                            && !output_text.contains_key("annotations") =>
                    {
                        content_changed = true;
                        let mut next = output_text.clone();
                        next.insert("annotations".into(), json!([]));
                        Value::Object(next)
                    }
                    _ => item_content.clone(),
                })
                .collect();
            if !content_changed {
                return Value::Object(normalized_message);
            }
            changed = true;
            normalized_message.insert("content".into(), Value::Array(content));
            Value::Object(normalized_message)
        })
        .collect();
    if !changed {
        return None;
    }
    let mut next = response.clone();
    next.insert("output".into(), Value::Array(output));
    Some(next)
}

fn is_event_stream(response: &FetchResponse) -> bool {
    response
        .headers
        .get("content-type")
        .is_some_and(|t| t.to_lowercase().contains("event-stream"))
}

fn parse_json_object(bytes: &[u8]) -> Option<Map<String, Value>> {
    let text = String::from_utf8_lossy(bytes);
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(object)) => Some(object),
        _ => None,
    }
}

fn as_record(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_message_ids_and_annotations_only_where_missing() {
        let body = json!({
            "id": "resp_1",
            "output": [
                { "type": "message", "content": [{ "type": "output_text", "text": "a" }] },
                { "type": "reasoning" },
            ],
        });
        let out = normalize_openai_responses_json(&body).expect("the body changes");
        let message = &out["output"][0];
        assert!(
            message["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("msg_"))
        );
        assert_eq!(message["content"][0]["annotations"], json!([]));
        let unchanged = json!({ "output": [{ "type": "message", "id": "m",
            "content": [{ "type": "output_text", "text": "a", "annotations": [] }] }] });
        assert_eq!(normalize_openai_responses_json(&unchanged), None);
    }
}
