//! Port of `apps/zcode-cli/packages/adapters/src/model/failure-ai-sdk-provider-error.ts` (100
//! lines): a known provider business code inside an AI SDK error.
//!
//! The error is its JSON record (see `failure_inspection`).

use serde_json::{Map, Value};

use super::failure_inspection::{get_api_call_error_data, get_response_headers, get_status_code};
use super::failure_provider_business_codes::get_provider_business_code_mapping;
use super::model_execution::{
    AiSdkProviderKind, ProviderBusinessError, ProviderBusinessErrorOptions, ProviderCode,
};

const MAX_SAFE_PROVIDER_FIELD_CHARS: i64 = 1_000;

/// Reads only the error object the AI SDK already parsed and exposed; an unknown business code
/// goes on through the generic classification (`readMappedAiSdkProviderBusinessError`).
pub fn read_mapped_ai_sdk_provider_business_error(error: &Value) -> Option<ProviderBusinessError> {
    let data = get_api_call_error_data(error).and_then(Value::as_object);
    let error_data = data
        .and_then(|d| d.get("error"))
        .and_then(Value::as_object)
        .or_else(|| error.as_object())?;

    // The code of the OpenAI-compatible schema is more specific than the type: the type may be
    // insufficient_quota for both a balance and an organization or project spend limit.
    let provider_code = [
        normalize_provider_code(error_data.get("code")),
        normalize_provider_code(error_data.get("type")),
    ]
    .into_iter()
    .flatten()
    .find(|candidate| get_provider_business_code_mapping(candidate).is_some())?;

    let status_code = get_status_code(error).and_then(|c| u16::try_from(c as i64).ok());
    Some(ProviderBusinessError::new(ProviderBusinessErrorOptions {
        provider_code: Some(ProviderCode::Text(provider_code)),
        provider_id: "unknown".into(),
        provider_kind: Some(AiSdkProviderKind::OpenAICompatible),
        provider_message: string_value(error_data.get("message")),
        provider_request_id: read_provider_request_id(data, error_data),
        response_body_summary: Some(summarize_ai_sdk_error_data(data, error_data)),
        response_headers: get_response_headers(error),
        response_status: status_code,
        status_code,
    }))
}

fn read_provider_request_id(
    data: Option<&Map<String, Value>>,
    error_data: &Map<String, Value>,
) -> Option<String> {
    for record in [data, Some(error_data)].into_iter().flatten() {
        for key in ["request_id", "requestId", "id"] {
            if let Some(value) = string_value(record.get(key)) {
                return Some(zc_json::utf16::slice(
                    &value,
                    0,
                    MAX_SAFE_PROVIDER_FIELD_CHARS,
                ));
            }
        }
    }
    None
}

fn summarize_ai_sdk_error_data(
    data: Option<&Map<String, Value>>,
    error_data: &Map<String, Value>,
) -> Map<String, Value> {
    let mut summary = Map::new();
    if let Some(data) = data {
        copy_scalar(data, &mut summary, "request_id");
        copy_scalar(data, &mut summary, "requestId");
    }
    let mut error_summary = Map::new();
    // ProviderBusinessError already cleans and cuts the message; the summary keeps only the
    // classification fields.
    for key in ["code", "type", "request_id", "requestId"] {
        copy_scalar(error_data, &mut error_summary, key);
    }
    summary.insert("error".into(), Value::Object(error_summary));
    summary
}

fn copy_scalar(source: &Map<String, Value>, target: &mut Map<String, Value>, key: &str) {
    if let Some(value @ (Value::String(_) | Value::Number(_) | Value::Bool(_))) = source.get(key) {
        target.insert(key.into(), value.clone());
    }
}

fn normalize_provider_code(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Number(number) => number
            .as_f64()
            .filter(|n| n.is_finite())
            .map(|n| zc_json::number::to_js_string(n.trunc())),
        other => string_value(Some(other)),
    }
}

fn string_value(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn maps_a_known_code_of_the_parsed_error_data() {
        let error = json!({
            "name": "AI_APICallError",
            "message": "quota",
            "statusCode": 429,
            "data": {"error": {"code": "insufficient_quota", "message": " no  credit ", "type": "x"}},
        });
        let mapped = read_mapped_ai_sdk_provider_business_error(&error)
            .unwrap_or_else(|| panic!("insufficient_quota is mapped"));
        assert_eq!(
            mapped.provider_code,
            Some(ProviderCode::Text("insufficient_quota".into()))
        );
        assert_eq!(mapped.provider_message, "no credit");
        assert_eq!(mapped.status_code, Some(429));
        assert!(read_mapped_ai_sdk_provider_business_error(&json!({"code": "nope"})).is_none());
    }
}
