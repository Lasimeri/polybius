//! Port of `apps/zcode-cli/packages/adapters/src/model/tool-call-validation.ts` (29 lines).

use serde_json::{Map, Value};
use zc_contracts::model::index::ModelErrorCode;

use super::errors::{AiSdkModelAdapterError, AiSdkModelAdapterErrorOptions};

/// Validates and trims a tool name (`normalizeModelToolName`). The error is boxed: the adapter
/// error carries its context and usage and is too large for an unboxed `Err`.
pub fn normalize_model_tool_name(
    value: &Value,
    context: Map<String, Value>,
) -> Result<String, Box<AiSdkModelAdapterError>> {
    if let Value::String(raw) = value {
        let tool_name = raw.trim();
        if !tool_name.is_empty() {
            return Ok(tool_name.to_string());
        }

        let has_closable_tool_call_id = matches!(
            context.get("toolCallId"),
            Some(Value::String(id)) if !id.trim().is_empty()
        );
        if context.get("providerExecuted") != Some(&Value::Bool(true)) && has_closable_tool_call_id
        {
            // A client-executed call with an empty name can still be closed under its id. An
            // error here would leave the model without a tool error for that id and stop the
            // whole turn.
            return Ok(raw.clone());
        }
    }

    Err(Box::new(AiSdkModelAdapterError::new(
        ModelErrorCode::InvalidModelResponse,
        "Model returned an invalid tool call: tool name is empty.",
        Some(AiSdkModelAdapterErrorOptions {
            context: Some(context),
            ..AiSdkModelAdapterErrorOptions::default()
        }),
    )))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn ctx(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn trims_keeps_closable_empty_names_and_rejects_the_rest() {
        assert_eq!(
            normalize_model_tool_name(&json!(" a "), Map::new()).ok(),
            Some("a".into())
        );
        assert_eq!(
            normalize_model_tool_name(&json!(" "), ctx(json!({"toolCallId": "c"}))).ok(),
            Some(" ".into())
        );
        let err = normalize_model_tool_name(
            &json!(""),
            ctx(json!({"toolCallId": "c", "providerExecuted": true})),
        )
        .err();
        assert_eq!(
            err.map(|e| e.message),
            Some("Model returned an invalid tool call: tool name is empty.".into())
        );
    }
}
