//! Port of `apps/zcode-cli/packages/adapters/src/model/failure-tls.ts` (43 lines).
//!
//! The thrown value is its JSON record (see `failure_inspection`); `ModelTlsValidationError`
//! is the record `{ name, message, code, cause }`, the shape of every error record of this
//! port (`zc_aisdk::error::AiError::to_json` starts with `name`, `message`). Its readers look
//! keys up by name.

use serde_json::{Map, Value, json};

const MODEL_TLS_VALIDATION_ERROR_CODE: &str = "MODEL_TLS_VALIDATION_FAILED";
const MODEL_TLS_VALIDATION_ERROR_NAME: &str = "ModelTlsValidationError";

/// `normalizeModelTlsFailure`.
pub fn normalize_model_tls_failure(error: Value) -> Value {
    let is_tls_error =
        error.get("name").and_then(Value::as_str) == Some(MODEL_TLS_VALIDATION_ERROR_NAME);
    if is_tls_error || !has_tls_failure_code(&error) {
        return error;
    }
    // The AI SDK adapter may forward only the outer error and lose the Node TLS cause.code; at
    // the provider fetch boundary it becomes a stable error code first, so later
    // classification never depends on runtime English text.
    let mut record = Map::new();
    record.insert("name".into(), json!(MODEL_TLS_VALIDATION_ERROR_NAME));
    record.insert(
        "message".into(),
        json!("TLS validation failed for the provider request."),
    );
    record.insert("code".into(), json!(MODEL_TLS_VALIDATION_ERROR_CODE));
    record.insert("cause".into(), error);
    Value::Object(record)
}

/// `isTlsFailure`.
pub fn is_tls_failure(code: Option<&str>) -> bool {
    let Some(normalized) = code.map(str::to_uppercase) else {
        return false;
    };
    normalized.contains("CERT")
        || normalized.contains("TLS")
        || normalized == "UNABLE_TO_VERIFY_LEAF_SIGNATURE"
}

fn has_tls_failure_code(error: &Value) -> bool {
    let Value::Object(record) = error else {
        return false;
    };
    if is_tls_failure(record.get("code").and_then(Value::as_str)) {
        return true;
    }
    record.get("cause").is_some_and(has_tls_failure_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifts_a_nested_tls_code() {
        let error = json!({"message": "fetch failed", "cause": {"code": "CERT_HAS_EXPIRED"}});
        let lifted = normalize_model_tls_failure(error);
        assert_eq!(lifted["code"], json!("MODEL_TLS_VALIDATION_FAILED"));
        assert_eq!(normalize_model_tls_failure(lifted.clone()), lifted);
        let plain = json!({"code": "ECONNRESET"});
        assert_eq!(normalize_model_tls_failure(plain.clone()), plain);
    }
}
