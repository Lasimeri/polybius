//! Port of `apps/zcode-cli/packages/adapters/src/model/provider-finish-business-error.ts` (256
//! lines): a provider business error carried by a `finish` or `error` stream part.
//!
//! The source is a JSON record (a part's JSON form or a thrown error's record). The `WeakSet`
//! of visited objects is a set of node addresses inside the one tree being walked, so the walk
//! order equals the original's: for each record its `providerMetadata`, `response`,
//! `response.body`, `body`, `error`, `data` and `choices` first, then its other object values.

use std::collections::{HashSet, VecDeque};

use serde_json::{Map, Value};

use super::failure_inspection::{get_http_response_status, get_response_headers};
use super::model_execution::{
    AiSdkProviderKind, ProviderBusinessError, ProviderBusinessErrorOptions, ProviderCode,
};
use super::runner_record::string_property;

const PROVIDER_BUSINESS_ERROR_WRAPPER_CODE: &str = "PROVIDER_BUSINESS_ERROR";

/// The options of [`detect_provider_business_finish_error`].
pub struct DetectProviderBusinessFinishErrorOptions<'a> {
    /// `providerId`.
    pub provider_id: &'a str,
    /// `providerKind`.
    pub provider_kind: Option<&'a str>,
    /// `source`.
    pub source: &'a Value,
}

/// `detectProviderBusinessFinishError`.
pub fn detect_provider_business_finish_error(
    options: DetectProviderBusinessFinishErrorOptions<'_>,
) -> Option<ProviderBusinessError> {
    let empty = Map::new();
    let record = options.source.as_object().unwrap_or(&empty);
    if !is_finish_like_record(record) {
        return None;
    }
    let raw_finish_reason = read_raw_finish_reason(record);
    let extracted = extract_business_failure_payload(options.source);
    let error_payload = record.get("error").and_then(Value::as_object);
    let provider_code = extracted
        .provider_code
        .clone()
        .or_else(|| normalize_stringish(record.get("providerCode")))
        .or_else(|| normalize_stringish(error_payload.and_then(|e| e.get("code"))));

    // An AI SDK error chunk often carries a plain Error.message (such as rate limited) without a
    // business code; matching on providerMessage alone would turn a retryable rate limit into a
    // ProviderBusinessError.
    let has_business_signal = provider_code.is_some()
        || raw_finish_reason.as_deref() == Some("provider_success_false")
        || record.get("isProviderBusinessError") == Some(&Value::Bool(true))
        || record.get("name").and_then(Value::as_str) == Some("ProviderBusinessError");
    if !has_business_signal {
        return None;
    }

    let to_u16 = |value: Option<f64>| value.and_then(|v| u16::try_from(v as i64).ok());
    Some(ProviderBusinessError::new(ProviderBusinessErrorOptions {
        provider_id: options.provider_id.to_string(),
        provider_kind: Some(normalize_provider_kind(options.provider_kind)),
        provider_code: provider_code.map(ProviderCode::Text),
        provider_message: extracted
            .provider_message
            .or_else(|| normalize_stringish(record.get("providerMessage")))
            .or_else(|| normalize_stringish(record.get("message")))
            .or_else(|| {
                (raw_finish_reason.as_deref() == Some("provider_success_false"))
                    .then(|| "Provider returned a business error.".to_string())
            }),
        provider_request_id: extracted.provider_request_id,
        response_body_summary: extracted.response_body_summary,
        // The AI SDK's error chunk wraps the fetch layer's business error again; without the
        // response headers retry-after would be lost before the retry computation.
        response_headers: extracted.response_headers,
        response_status: to_u16(extracted.response_status),
        status_code: to_u16(extracted.status_code),
    }))
}

fn normalize_provider_kind(value: Option<&str>) -> AiSdkProviderKind {
    match value {
        Some("openai") => AiSdkProviderKind::OpenAI,
        Some("anthropic") => AiSdkProviderKind::Anthropic,
        _ => AiSdkProviderKind::OpenAICompatible,
    }
}

fn is_finish_like_record(record: &Map<String, Value>) -> bool {
    let chunk_type = string_property(record, "type");
    if matches!(chunk_type.as_deref(), Some("finish") | Some("error")) {
        return true;
    }
    if string_property(record, "finishReason").is_some() || read_raw_finish_reason(record).is_some()
    {
        return true;
    }
    record.get("isProviderBusinessError") == Some(&Value::Bool(true))
        || record.get("name").and_then(Value::as_str) == Some("ProviderBusinessError")
}

fn read_raw_finish_reason(record: &Map<String, Value>) -> Option<String> {
    string_property(record, "rawFinishReason").or_else(|| {
        record
            .get("providerMetadata")
            .and_then(Value::as_object)
            .and_then(|meta| string_property(meta, "rawFinishReason"))
    })
}

struct Extracted {
    provider_code: Option<String>,
    provider_message: Option<String>,
    provider_request_id: Option<String>,
    response_headers: Option<Vec<(String, String)>>,
    response_body_summary: Option<Map<String, Value>>,
    response_status: Option<f64>,
    status_code: Option<f64>,
}

fn extract_business_failure_payload(record: &Value) -> Extracted {
    let candidates = collect_candidate_records(record);
    Extracted {
        provider_code: candidates.iter().find_map(|c| read_provider_code(c)),
        provider_message: candidates.iter().find_map(|c| read_provider_message(c)),
        provider_request_id: candidates.iter().find_map(|c| read_provider_request_id(c)),
        response_headers: candidates.iter().find_map(|c| {
            get_response_headers(&Value::Object((*c).clone())).filter(|h| !h.is_empty())
        }),
        response_body_summary: candidates
            .iter()
            .find(|c| has_business_signal(c))
            .map(|c| (*c).clone()),
        response_status: candidates
            .iter()
            .find_map(|c| get_http_response_status(&Value::Object((*c).clone()))),
        status_code: candidates.iter().find_map(|c| read_status_code(c)),
    }
}

fn collect_candidate_records(root: &Value) -> Vec<&Map<String, Value>> {
    let mut result = Vec::new();
    let mut seen: HashSet<*const Value> = HashSet::new();
    let mut queue: VecDeque<&Value> = VecDeque::from([root]);
    while let Some(current) = queue.pop_front() {
        if !(current.is_object() || current.is_array()) {
            continue;
        }
        if !seen.insert(current as *const Value) {
            continue;
        }
        if let Value::Array(items) = current {
            queue.extend(items.iter());
            continue;
        }
        let Value::Object(record) = current else {
            continue;
        };
        result.push(record);
        for key in ["providerMetadata", "response"] {
            if let Some(value) = record.get(key) {
                queue.push_back(value);
            }
        }
        if let Some(body) = record.get("response").and_then(|r| r.get("body")) {
            queue.push_back(body);
        }
        for key in ["body", "error", "data", "choices"] {
            if let Some(value) = record.get(key) {
                queue.push_back(value);
            }
        }
        // zcode-plan business errors may sit only deep inside the finish chunk's JSON (such as
        // response.body); a scan of the fixed field chain alone would miss 3007 and core would
        // report a suspicious empty answer.
        queue.extend(record.values().filter(|v| v.is_object() || v.is_array()));
    }
    result
}

fn read_provider_code(record: &Map<String, Value>) -> Option<String> {
    let error = record.get("error").and_then(Value::as_object);
    let context = record.get("context").and_then(Value::as_object);
    fn from<'v>(r: Option<&'v Map<String, Value>>, key: &str) -> Option<&'v Value> {
        r.and_then(|r| r.get(key))
    }
    normalize_provider_code(record.get("providerCode"))
        .or_else(|| normalize_provider_code(from(error, "providerCode")))
        .or_else(|| normalize_provider_code(from(context, "providerCode")))
        .or_else(|| normalize_provider_code(record.get("error_code")))
        .or_else(|| normalize_provider_code(from(error, "error_code")))
        // When a ProviderBusinessError enters an AI SDK chunk again the outer code is the
        // wrapper type; the real upstream code is in providerCode or the nested body.
        .or_else(|| normalize_provider_code(record.get("code")))
        .or_else(|| normalize_provider_code(from(error, "code")))
        .or_else(|| normalize_provider_code(from(context, "code")))
        // BigModel / Z.AI SSE error chunks sometimes carry only a `[1302][...][request_id]`
        // message; only this strict prefix is parsed.
        .or_else(|| read_big_model_bracketed_business_code(record.get("message")))
        .or_else(|| read_big_model_bracketed_business_code(record.get("providerMessage")))
        .or_else(|| read_big_model_bracketed_business_code(from(error, "message")))
        .or_else(|| read_big_model_bracketed_business_code(from(error, "providerMessage")))
        .or_else(|| read_big_model_bracketed_business_code(from(context, "message")))
        .or_else(|| read_big_model_bracketed_business_code(from(context, "providerMessage")))
}

fn read_provider_message(record: &Map<String, Value>) -> Option<String> {
    let error = record.get("error").and_then(Value::as_object);
    let context = record.get("context").and_then(Value::as_object);
    let from =
        |r: Option<&Map<String, Value>>, key: &str| normalize_stringish(r.and_then(|r| r.get(key)));
    normalize_stringish(record.get("msg"))
        .or_else(|| normalize_stringish(record.get("providerMessage")))
        .or_else(|| normalize_stringish(record.get("message")))
        .or_else(|| from(error, "msg"))
        .or_else(|| from(error, "providerMessage"))
        .or_else(|| from(error, "message"))
        .or_else(|| from(context, "providerMessage"))
        .or_else(|| from(context, "msg"))
        .or_else(|| from(context, "message"))
}

fn read_provider_request_id(record: &Map<String, Value>) -> Option<String> {
    let error = record.get("error").and_then(Value::as_object);
    let from = |key: &str| normalize_stringish(error.and_then(|r| r.get(key)));
    normalize_stringish(record.get("request_id"))
        .or_else(|| normalize_stringish(record.get("requestId")))
        .or_else(|| normalize_stringish(record.get("id")))
        .or_else(|| from("request_id"))
        .or_else(|| from("requestId"))
        .or_else(|| from("id"))
}

fn read_status_code(record: &Map<String, Value>) -> Option<f64> {
    to_finite_number(record.get("statusCode")).or_else(|| to_finite_number(record.get("status")))
}

fn has_business_signal(record: &Map<String, Value>) -> bool {
    read_provider_code(record).is_some()
        || read_provider_message(record).is_some()
        || record
            .get("allowed_models")
            .and_then(Value::as_array)
            .is_some_and(|models| !models.is_empty())
}

fn normalize_stringish(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Number(n) => n
            .as_f64()
            .filter(|n| n.is_finite())
            .map(|n| zc_json::number::to_js_string(n.trunc())),
        Value::String(text) => {
            let normalized = text.trim();
            (!normalized.is_empty()).then(|| normalized.to_string())
        }
        _ => None,
    }
}

fn normalize_provider_code(value: Option<&Value>) -> Option<String> {
    normalize_stringish(value).filter(|n| n.to_uppercase() != PROVIDER_BUSINESS_ERROR_WRAPPER_CODE)
}

/// `/^\[(\d{4})\](?=\[)/` over the trimmed text.
fn read_big_model_bracketed_business_code(value: Option<&Value>) -> Option<String> {
    let message = normalize_stringish(value)?;
    let bytes = message.as_bytes();
    (bytes.len() >= 7
        && bytes[0] == b'['
        && bytes[1..5].iter().all(u8::is_ascii_digit)
        && bytes[5] == b']'
        && bytes[6] == b'[')
        .then(|| message[1..5].to_string())
}

fn to_finite_number(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|n| n.is_finite())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn finds_a_business_code_deep_in_the_finish_part() {
        let part = json!({
            "type": "finish",
            "finishReason": "stop",
            "providerMetadata": {"response": {"body": {"success": false, "code": 3007, "msg": "denied"}}},
        });
        let error =
            detect_provider_business_finish_error(DetectProviderBusinessFinishErrorOptions {
                provider_id: "p",
                provider_kind: Some("openai-compatible"),
                source: &part,
            })
            .unwrap_or_else(|| panic!("code 3007 is a business signal"));
        assert_eq!(error.provider_code, Some(ProviderCode::Text("3007".into())));
        assert_eq!(error.provider_message, "denied");
        let plain = json!({"type": "error", "error": {"message": "rate limited"}});
        assert!(
            detect_provider_business_finish_error(DetectProviderBusinessFinishErrorOptions {
                provider_id: "p",
                provider_kind: None,
                source: &plain,
            })
            .is_none()
        );
    }
}
