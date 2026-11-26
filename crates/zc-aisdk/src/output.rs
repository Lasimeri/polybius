//! `Output` of `ai` 6.0.193 (`src/generate-text/output.ts`) for the two forms ZCodium uses:
//! `text()` (the default) and `Output.object({ schema: jsonSchema(schema) })` in `generate_text`.
//!
//! `Output.array`, `Output.choice`, `Output.json`, partial output streams and element streams
//! are not ported (no caller). A `jsonSchema` without validator accepts any parsed JSON, so the
//! object output only checks that the text parses; a [`Output::Object::validate`] schema adds
//! validation for Rust callers.

use serde_json::Value;
use zc_schema::schema::Schema;

use crate::error::AiError;
use crate::http::{ParseResult, safe_parse_json, validate_types};
use crate::types::ResponseFormat;

/// The output specification.
#[derive(Debug, Clone, Default)]
pub enum Output {
    /// Plain text (`text()`).
    #[default]
    Text,
    /// A JSON object matching a schema (`Output.object`).
    Object {
        /// The JSON Schema.
        schema: Value,
        /// An optional name.
        name: Option<String>,
        /// An optional description.
        description: Option<String>,
        /// An optional validator.
        validate: Option<Schema>,
    },
}

impl Output {
    /// `Output.object({ schema: jsonSchema(schema) })`.
    pub fn object(schema: Value) -> Output {
        Output::Object {
            schema,
            name: None,
            description: None,
            validate: None,
        }
    }

    /// `responseFormat`.
    pub fn response_format(&self) -> ResponseFormat {
        match self {
            Output::Text => ResponseFormat::Text,
            Output::Object {
                schema,
                name,
                description,
                ..
            } => ResponseFormat::Json {
                schema: Some(schema.clone()),
                name: name.clone(),
                description: description.clone(),
            },
        }
    }

    /// `parseCompleteOutput({ text })`: the text itself, or the parsed (and validated) object;
    /// failures are `NoObjectGeneratedError`.
    pub fn parse_complete_output(&self, text: &str) -> Result<Value, AiError> {
        match self {
            Output::Text => Ok(Value::String(text.to_string())),
            Output::Object { validate, .. } => {
                let value = match safe_parse_json(text, None) {
                    ParseResult::Success { value, .. } => value,
                    ParseResult::Failure { error, .. } => {
                        return Err(AiError::NoObjectGenerated {
                            message: "No object generated: could not parse the response.".into(),
                            text: Some(text.to_string()),
                            cause: Some(Box::new(error)),
                        });
                    }
                };
                match validate {
                    None => Ok(value),
                    Some(schema) => {
                        validate_types(&value, schema).map_err(|error| AiError::NoObjectGenerated {
                            message: "No object generated: response did not match schema.".into(),
                            text: Some(text.to_string()),
                            cause: Some(Box::new(error)),
                        })
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn object_output_parses_or_fails() {
        let output = Output::object(json!({"type": "object"}));
        assert_eq!(
            output.parse_complete_output("{\"a\":1}").ok(),
            Some(json!({"a": 1}))
        );
        let error = output.parse_complete_output("not json").err();
        assert_eq!(
            error.map(|e| e.message()).as_deref(),
            Some("No object generated: could not parse the response.")
        );
        assert_eq!(
            Output::Text.parse_complete_output("x").ok(),
            Some(json!("x"))
        );
        assert_eq!(Output::Text.response_format(), ResponseFormat::Text);
    }
}
