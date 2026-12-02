//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/provider-business-error.ts`: a
//! provider's business failure (`success: false` or a non-zero code) found in provider metadata
//! or in a thrown value.
//!
//! The thrown value (`unknown`) is a `serde_json::Value`: the record of the error's properties
//! (PORTING section 4). A JavaScript `Error` keeps `message` and `name` out of
//! `Object.entries`; a record built for this function decides itself whether it lists them.
//! The breadth-first walk keeps the original's identity set (by address); a JSON tree has no
//! shared nodes, so it never skips one. Keys are visited in JavaScript order
//! (`zc_json::stringify::js_entries`).

use std::collections::{HashSet, VecDeque};

use serde_json::{Map, Value};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_json::number::{is_js_whitespace, parse_js_number, to_js_string};
use zc_json::stringify::js_entries;

use super::data::is_plain_record;

/// `ProviderBusinessMetadataFailure`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderBusinessMetadataFailure {
    /// The provider's message, or a generic one.
    pub message: String,
    /// The provider's code.
    pub provider_code: Option<String>,
    /// The scalar fields of the failing record.
    pub response_body_summary: Option<Map<String, Value>>,
}

/// `findProviderBusinessFailureInMetadata`: the first record (breadth first) that reports a
/// business failure.
pub fn find_provider_business_failure_in_metadata(
    provider_metadata: Option<&Map<String, Value>>,
) -> Option<ProviderBusinessMetadataFailure> {
    let provider_metadata = provider_metadata?;

    let root = Value::Object(provider_metadata.clone());
    let mut queue: VecDeque<&Value> = VecDeque::from([&root]);
    let mut seen: HashSet<*const Value> = HashSet::new();

    while let Some(current) = queue.pop_front() {
        if !current.is_object() && !current.is_array() {
            continue;
        }
        if !seen.insert(current as *const Value) {
            continue;
        }

        if let Value::Array(items) = current {
            for item in items {
                queue.push_back(item);
            }
            continue;
        }

        let Some(record) = current.as_object() else {
            continue;
        };
        let provider_code = read_provider_business_code(record);
        let provider_message = read_provider_business_message(record);
        let failed_by_success = record.get("success") == Some(&Value::Bool(false));
        let failed_by_code = is_non_zero_provider_business_code(provider_code.as_deref());

        if failed_by_success || failed_by_code {
            return Some(ProviderBusinessMetadataFailure {
                message: provider_message
                    .unwrap_or_else(|| "Provider returned a business error.".to_string()),
                provider_code,
                response_body_summary: summarize_provider_business_metadata_body(record),
            });
        }

        for (_, nested) in js_entries(record) {
            if nested.is_object() || nested.is_array() {
                queue.push_back(nested);
            }
        }
    }

    None
}

/// `createCoreErrorFromProviderBusinessLike`: a recoverable, not retryable model error when the
/// thrown value reports a business failure.
pub fn create_core_error_from_provider_business_like(error: &Value) -> Option<CoreError> {
    let failure = read_provider_business_failure_from_unknown(error)?;

    let mut context = Map::new();
    if let Some(provider_code) = failure.provider_code.filter(|code| !code.is_empty()) {
        context.insert("providerCode".to_string(), Value::String(provider_code));
    }
    if let Some(summary) = failure.response_body_summary {
        context.insert("responseBodySummary".to_string(), Value::Object(summary));
    }
    Some(create_core_error(
        CoreErrorType::ModelError,
        &failure.message,
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            retryable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// `readProviderBusinessFailureFromUnknown`: a flagged business error, then its `context`
/// (with the outer message as a fallback), then the record itself.
fn read_provider_business_failure_from_unknown(
    error: &Value,
) -> Option<ProviderBusinessMetadataFailure> {
    let record = error.as_object()?;
    if record.get("isProviderBusinessError") == Some(&Value::Bool(true))
        || record.get("name").and_then(Value::as_str) == Some("ProviderBusinessError")
    {
        return read_provider_business_failure_from_record(record);
    }

    let context = record
        .get("context")
        .filter(|context| is_plain_record(context))
        .and_then(Value::as_object);
    if let Some(context) = context {
        // `a ?? b`: both `undefined` and `null` fall through. A `null` stands for the
        // original's `undefined` value: every reader below skips both alike.
        let present = |value: Option<&Value>| value.filter(|value| !value.is_null()).cloned();
        let msg = present(context.get("msg"))
            .or_else(|| present(context.get("providerMessage")))
            .or_else(|| present(record.get("message")));
        let message = present(context.get("message")).or_else(|| present(record.get("message")));
        let code = present(context.get("providerCode")).or_else(|| present(context.get("code")));
        let mut merged = context.clone();
        merged.insert("msg".to_string(), msg.unwrap_or(Value::Null));
        merged.insert("message".to_string(), message.unwrap_or(Value::Null));
        merged.insert("code".to_string(), code.unwrap_or(Value::Null));
        if let Some(context_failure) = read_provider_business_failure_from_record(&merged) {
            return Some(context_failure);
        }
    }

    read_provider_business_failure_from_record(record)
}

/// `readProviderBusinessFailureFromRecord`.
fn read_provider_business_failure_from_record(
    record: &Map<String, Value>,
) -> Option<ProviderBusinessMetadataFailure> {
    let provider_code = read_provider_business_code(record);
    let provider_message = read_provider_business_message(record);
    let failed_by_success = record.get("success") == Some(&Value::Bool(false));
    let failed_by_code = is_non_zero_provider_business_code(provider_code.as_deref());

    if !failed_by_success && !failed_by_code {
        return None;
    }

    Some(ProviderBusinessMetadataFailure {
        message: provider_message
            .unwrap_or_else(|| "Provider returned a business error.".to_string()),
        provider_code,
        response_body_summary: summarize_provider_business_metadata_body(record),
    })
}

/// `readProviderBusinessCode`: the first code of the record, its `error` and its `context`.
fn read_provider_business_code(record: &Map<String, Value>) -> Option<String> {
    let error_record = record.get("error").and_then(Value::as_object);
    let context_record = record.get("context").and_then(Value::as_object);
    normalize_provider_business_code(record.get("code"))
        .or_else(|| normalize_provider_business_code(record.get("providerCode")))
        .or_else(|| normalize_provider_business_code(record.get("error_code")))
        .or_else(|| {
            normalize_provider_business_code(error_record.and_then(|error| error.get("code")))
        })
        .or_else(|| {
            normalize_provider_business_code(
                error_record.and_then(|error| error.get("providerCode")),
            )
        })
        .or_else(|| {
            normalize_provider_business_code(error_record.and_then(|error| error.get("error_code")))
        })
        .or_else(|| {
            normalize_provider_business_code(
                context_record.and_then(|context| context.get("providerCode")),
            )
        })
        .or_else(|| {
            normalize_provider_business_code(context_record.and_then(|context| context.get("code")))
        })
}

/// `readProviderBusinessMessage`: the first message of the record, its `error` and its
/// `context`.
fn read_provider_business_message(record: &Map<String, Value>) -> Option<String> {
    let error_record = record.get("error").and_then(Value::as_object);
    let context_record = record.get("context").and_then(Value::as_object);
    let error_field = |key: &str| error_record.and_then(|error| error.get(key));
    let context_field = |key: &str| context_record.and_then(|context| context.get(key));
    normalize_provider_business_message(record.get("msg"))
        .or_else(|| normalize_provider_business_message(record.get("providerMessage")))
        .or_else(|| normalize_provider_business_message(record.get("message")))
        .or_else(|| normalize_provider_business_message(error_field("msg")))
        .or_else(|| normalize_provider_business_message(error_field("providerMessage")))
        .or_else(|| normalize_provider_business_message(error_field("message")))
        .or_else(|| normalize_provider_business_message(context_field("providerMessage")))
        .or_else(|| normalize_provider_business_message(context_field("msg")))
        .or_else(|| normalize_provider_business_message(context_field("message")))
}

/// `summarizeProviderBusinessMetadataBody`: the string, number and boolean fields and the lists
/// of strings, in key order.
fn summarize_provider_business_metadata_body(
    record: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let mut summary = Map::new();
    for (key, value) in js_entries(record) {
        if value.is_string() || value.is_number() || value.is_boolean() {
            summary.insert(key.clone(), value.clone());
            continue;
        }
        if let Value::Array(items) = value
            && items.iter().all(Value::is_string)
        {
            summary.insert(key.clone(), value.clone());
        }
    }

    if summary.is_empty() {
        None
    } else {
        Some(summary)
    }
}

/// `normalizeProviderBusinessCode`: a finite number truncated to an integer, or a non-blank
/// trimmed string.
fn normalize_provider_business_code(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Number(number) => number
            .as_f64()
            .filter(|number| number.is_finite())
            .map(|number| to_js_string(number.trunc())),
        Value::String(text) => {
            let normalized = text.trim_matches(is_js_whitespace);
            if normalized.is_empty() {
                None
            } else {
                Some(normalized.to_string())
            }
        }
        _ => None,
    }
}

/// `normalizeProviderBusinessMessage`: a non-blank trimmed string.
fn normalize_provider_business_message(value: Option<&Value>) -> Option<String> {
    let normalized = value?.as_str()?.trim_matches(is_js_whitespace);
    if normalized.is_empty() {
        None
    } else {
        Some(normalized.to_string())
    }
}

/// `isNonZeroProviderBusinessCode`: a code that is not numerically zero (a code that is no
/// number counts as a failure).
fn is_non_zero_provider_business_code(value: Option<&str>) -> bool {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return false;
    };

    let numeric = parse_js_number(value);
    if numeric.is_finite() {
        numeric != 0.0
    } else {
        true
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn failure(metadata: Value) -> Option<Value> {
        find_provider_business_failure_in_metadata(metadata.as_object()).map(|failure| {
            let mut record = Map::new();
            record.insert("message".to_string(), json!(failure.message));
            if let Some(code) = failure.provider_code {
                record.insert("providerCode".to_string(), json!(code));
            }
            if let Some(summary) = failure.response_body_summary {
                record.insert("responseBodySummary".to_string(), Value::Object(summary));
            }
            Value::Object(record)
        })
    }

    fn core(error: Value) -> Option<Value> {
        create_core_error_from_provider_business_like(&error).map(|error| {
            json!({
                "type": error.type_.as_str(),
                "code": error.code,
                "message": error.message,
                "context": error.context,
                "recoverable": error.recoverable,
                "retryable": error.retryable,
            })
        })
    }

    fn same(actual: Option<Value>, expected: &str) {
        let actual = actual.map(|value| zc_json::stringify::to_string(&value));
        assert_eq!(actual.as_deref(), Some(expected));
    }

    // Every expected value below is printed by the original: lanes/t6/batch1_probe.ts.

    #[test]
    fn metadata_failures() {
        assert_eq!(find_provider_business_failure_in_metadata(None), None);
        same(
            failure(
                json!({"openai": {"success": false, "msg": " quota ", "code": 3007, "extra": {"deep": true}, "tags": ["a", "b"], "mixed": ["a", 1], "nil": null}}),
            ),
            r#"{"message":"quota","providerCode":"3007","responseBodySummary":{"success":false,"msg":" quota ","code":3007,"tags":["a","b"]}}"#,
        );
        assert_eq!(failure(json!({"a": {"error": {"code": "0"}}})), None);
        same(
            failure(json!({"x": [{"code": "E42", "message": "bad"}]})),
            r#"{"message":"bad","providerCode":"E42","responseBodySummary":{"code":"E42","message":"bad"}}"#,
        );
        same(
            failure(json!({"code": 12.7})),
            r#"{"message":"Provider returned a business error.","providerCode":"12","responseBodySummary":{"code":12.7}}"#,
        );
        same(
            failure(json!({"success": false})),
            r#"{"message":"Provider returned a business error.","responseBodySummary":{"success":false}}"#,
        );
        same(
            failure(
                json!({"meta": {"error": {"error_code": " 1113 ", "providerMessage": "  \u{4f59}\u{989d}\u{4e0d}\u{8db3} "}}}),
            ),
            "{\"message\":\"\u{4f59}\u{989d}\u{4e0d}\u{8db3}\",\"providerCode\":\"1113\"}",
        );
        assert_eq!(failure(json!({"code": "  ", "message": "ok"})), None);
    }

    #[test]
    fn business_like_errors() {
        same(
            core(json!({"isProviderBusinessError": true, "message": "m", "code": 1001})),
            r#"{"type":"model_error","code":"MODEL_ERROR","message":"m","context":{"providerCode":"1001","responseBodySummary":{"isProviderBusinessError":true,"message":"m","code":1001}},"recoverable":true,"retryable":false}"#,
        );
        assert_eq!(
            core(json!({"name": "ProviderBusinessError", "code": "0", "message": "zero"})),
            None
        );
        same(
            core(json!({"name": "Error", "message": "outer", "context": {"providerCode": "3007"}})),
            r#"{"type":"model_error","code":"MODEL_ERROR","message":"outer","context":{"providerCode":"3007","responseBodySummary":{"providerCode":"3007","msg":"outer","message":"outer","code":"3007"}},"recoverable":true,"retryable":false}"#,
        );
        same(
            core(json!({"message": "outer", "context": {"msg": "inner", "code": 7}})),
            r#"{"type":"model_error","code":"MODEL_ERROR","message":"inner","context":{"providerCode":"7","responseBodySummary":{"msg":"inner","code":7,"message":"outer"}},"recoverable":true,"retryable":false}"#,
        );
        assert_eq!(core(json!("x")), None);
        assert_eq!(core(json!({"message": "no"})), None);
        same(
            core(json!({"error": {"code": 401, "message": "denied"}})),
            r#"{"type":"model_error","code":"MODEL_ERROR","message":"denied","context":{"providerCode":"401"},"recoverable":true,"retryable":false}"#,
        );
    }
}
