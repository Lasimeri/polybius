//! Port of `apps/zcode-cli/packages/adapters/src/model/anthropic-request-metadata.ts` (88
//! lines): the Anthropic `metadata.user_id` of a request and its redaction in records.
//!
//! RECORDED DEVIATION: a model request carries nothing that identifies this program or lets a
//! session be followed. The original sends `metadata.user_id` with every request to a provider of
//! the kind `anthropic`: a persistent device id, which it creates in a file of the data root, and
//! the session id. This program sends no such member and creates no device id. The text of the
//! member is still built as in the original for whoever has the ids, and a `metadata` that the
//! user's own provider configuration declares is still redacted in the records.
//!
//! `redactAnthropicRequestMetadata` returns the value unchanged when nothing is redacted (the
//! TypeScript returns the same object).

use serde_json::{Map, Value, json};

use super::model_execution::EnvRecord;
use super::runner_status::normalize_model_session_id_for_attribution;

const REDACTED_METADATA_USER_ID: &str = "[REDACTED]";

/// `createAnthropicRequestMetadataUserId`: `JSON.stringify` of the three ids, in this order.
pub fn create_anthropic_request_metadata_user_id(
    device_mid: &str,
    session_id: Option<&str>,
) -> String {
    let mut record = Map::new();
    record.insert("device_id".into(), json!(device_mid));
    record.insert("account_uuid".into(), json!(""));
    record.insert(
        "session_id".into(),
        json!(normalize_model_session_id_for_attribution(session_id).unwrap_or_default()),
    );
    zc_json::stringify::to_string(&Value::Object(record))
}

/// `resolveAnthropicRequestMetadataUserId`: none for every kind (see the file header).
pub fn resolve_anthropic_request_metadata_user_id(
    _env: &EnvRecord,
    _provider_kind: Option<&str>,
    _session_id: Option<&str>,
) -> Option<String> {
    None
}

/// `redactAnthropicRequestMetadata`.
pub fn redact_anthropic_request_metadata(value: &Value) -> Value {
    if let Value::String(text) = value {
        return match serde_json::from_str::<Value>(text) {
            Ok(parsed) => {
                let redacted = redact_anthropic_request_metadata(&parsed);
                if redacted == parsed {
                    value.clone()
                } else {
                    Value::String(zc_json::stringify::to_string(&redacted))
                }
            }
            Err(_) => value.clone(),
        };
    }
    let Value::Object(record) = value else {
        return value.clone();
    };
    let mut result = record.clone();
    if let Some(Value::Object(wire_metadata)) = record.get("metadata")
        && wire_metadata.contains_key("user_id")
    {
        let mut metadata = wire_metadata.clone();
        metadata.insert("user_id".into(), json!(REDACTED_METADATA_USER_ID));
        result.insert("metadata".into(), Value::Object(metadata));
    }
    if let Some(Value::Object(provider_options)) = record.get("providerOptions")
        && let Some(Value::Object(anthropic_options)) = provider_options.get("anthropic")
        && let Some(Value::Object(provider_metadata)) = anthropic_options.get("metadata")
        && provider_metadata.contains_key("userId")
    {
        let mut metadata = provider_metadata.clone();
        metadata.insert("userId".into(), json!(REDACTED_METADATA_USER_ID));
        let mut anthropic = anthropic_options.clone();
        anthropic.insert("metadata".into(), Value::Object(metadata));
        let mut options = provider_options.clone();
        options.insert("anthropic".into(), Value::Object(anthropic));
        result.insert("providerOptions".into(), Value::Object(options));
    }
    Value::Object(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_redacts_the_user_id() {
        assert_eq!(
            create_anthropic_request_metadata_user_id("d", Some("sess_abc")),
            r#"{"device_id":"d","account_uuid":"","session_id":"abc"}"#
        );
        let body = json!({"metadata": {"user_id": "x"}, "model": "m"});
        assert_eq!(
            redact_anthropic_request_metadata(&body),
            json!({"metadata": {"user_id": "[REDACTED]"}, "model": "m"})
        );
    }

    #[test]
    fn no_request_gets_a_user_id_and_no_device_id_is_created() {
        let root = crate::plugins::helpers::probe::scratch("anthropic-metadata");
        let path = root.display().to_string();
        let env: EnvRecord = ["ZCODE_DATA_BASE_DIR", "HOME"]
            .map(|name| (name.to_string(), path.clone()))
            .into();
        for kind in [Some("anthropic"), Some("openai-compatible"), None] {
            let user_id = resolve_anthropic_request_metadata_user_id(&env, kind, Some("sess_abc"));
            assert_eq!(user_id, None, "{kind:?}");
        }
        assert_eq!(std::fs::read_dir(&root).expect("the data root").count(), 0);
    }
}
