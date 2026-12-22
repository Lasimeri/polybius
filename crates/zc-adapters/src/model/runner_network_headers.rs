//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-network-headers.ts` (82 lines):
//! header redaction for logs and debug records.
//!
//! The input is a JSON value: a `Headers` object arrives as its record (`[name, value]` pairs
//! or an object), so the `forEach` branch is the array or object branch.

use serde_json::{Map, Value};
use zc_shared::request_security_edition::policy::request_security_sensitive_headers;

const HEADER_REDACTION_VALUE: &str = "[redacted]";

const REDACTED_HEADER_NAMES: [&str; 8] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "api-key",
    "openai-api-key",
    "x-off-peak-ticket-id",
];

/// `sanitizeModelNetworkHeaders`: lowercase names, secret values redacted.
pub fn sanitize_model_network_headers(value: Option<&Value>) -> Map<String, Value> {
    let headers = normalize_model_network_headers(value);
    let mut sanitized = Map::new();
    for (name, header_value) in headers {
        let normalized_name = name.to_lowercase();
        let text = if should_redact_header(&normalized_name) {
            HEADER_REDACTION_VALUE.to_string()
        } else {
            header_value
        };
        sanitized.insert(normalized_name, Value::String(text));
    }
    sanitized
}

/// [`sanitize_model_network_headers`] over a header list.
pub fn sanitize_header_record(headers: &[(String, String)]) -> Map<String, Value> {
    let value = Value::Array(
        headers
            .iter()
            .map(|(name, value)| {
                Value::Array(vec![
                    Value::String(name.clone()),
                    Value::String(value.clone()),
                ])
            })
            .collect(),
    );
    sanitize_model_network_headers(Some(&value))
}

fn should_redact_header(normalized_name: &str) -> bool {
    request_security_sensitive_headers().contains(&normalized_name)
        || REDACTED_HEADER_NAMES.contains(&normalized_name)
        || normalized_name.contains("authorization")
        || normalized_name.contains("api-key")
        || normalized_name.contains("token")
        || normalized_name.contains("secret")
        || normalized_name.contains("cookie")
}

fn normalize_model_network_headers(value: Option<&Value>) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut set = |name: &str, text: String| match headers.iter_mut().find(|(key, _)| key == name) {
        Some(entry) => entry.1 = text,
        None => headers.push((name.to_string(), text)),
    };
    match value {
        Some(Value::Array(items)) => {
            for item in items {
                let Some(pair) = item.as_array().filter(|pair| pair.len() >= 2) else {
                    continue;
                };
                let Some(name) = pair[0].as_str() else {
                    continue;
                };
                set(name, header_value_to_string(&pair[1]));
            }
        }
        Some(Value::Object(record)) => {
            for (name, header_value) in zc_json::stringify::js_entries(record) {
                set(name, header_value_to_string(header_value));
            }
        }
        _ => {}
    }
    headers
}

fn header_value_to_string(value: &Value) -> String {
    match value {
        Value::Array(items) => items
            .iter()
            .map(header_value_to_string)
            .collect::<Vec<_>>()
            .join(", "),
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(number) => zc_json::number::to_js_string(number.as_f64().unwrap_or(0.0)),
        Value::Bool(flag) => flag.to_string(),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn redacts_secret_headers_and_lowercases_names() {
        let sanitized = sanitize_model_network_headers(Some(&json!({
            "Authorization": "Bearer k",
            "X-Trace": ["a", 1],
            "x-session-token": "t",
        })));
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(sanitized)),
            r#"{"authorization":"[redacted]","x-trace":"a, 1","x-session-token":"[redacted]"}"#
        );
    }
}
