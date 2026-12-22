//! Port of `apps/zcode-cli/packages/adapters/src/model/tool-input-normalization.ts` (73 lines):
//! recovery of malformed tool input JSON into an empty object.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::logging::logger::{LogContext, LogStatus, Logger};

/// Which SDK call produced the input (`"generateText" | "streamText"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolInputSource {
    /// `"generateText"`.
    GenerateText,
    /// `"streamText"`.
    StreamText,
}

impl ToolInputSource {
    fn as_str(self) -> &'static str {
        match self {
            ToolInputSource::GenerateText => "generateText",
            ToolInputSource::StreamText => "streamText",
        }
    }
}

/// The options of [`normalize_model_tool_input`] (`NormalizeModelToolInputOptions`).
#[derive(Clone)]
pub struct NormalizeModelToolInputOptions {
    /// The logger.
    pub logger: Option<Arc<dyn Logger>>,
    /// The source call.
    pub source: ToolInputSource,
    /// The tool.
    pub tool_name: Option<String>,
}

/// The raw input of a tool call: absent, a parsed JSON value, or the raw string the provider
/// sent (`unknown` in the TypeScript, where it is one of these three).
#[derive(Debug, Clone, PartialEq)]
pub enum ModelToolInput {
    /// `undefined`.
    Undefined,
    /// A value that is not a string.
    Value(Value),
    /// A string to parse.
    Text(String),
}

/// Normalizes a tool input to a JSON value (`normalizeModelToolInput`).
pub fn normalize_model_tool_input(
    input: ModelToolInput,
    options: &NormalizeModelToolInputOptions,
) -> Value {
    let text = match input {
        ModelToolInput::Undefined => return Value::Object(Map::new()),
        ModelToolInput::Value(Value::Null) => {
            // Upstream already parsed the legal JSON literal "null" into a native null; the
            // recovery is the same as for a string that parses to null and no length is faked.
            warn_and_recover_malformed_tool_input("TypeError", options, InputContext::NullType);
            return Value::Object(Map::new());
        }
        ModelToolInput::Value(Value::String(text)) | ModelToolInput::Text(text) => text,
        ModelToolInput::Value(value) => return value,
    };
    if text.is_empty() {
        return Value::Object(Map::new());
    }

    let error_type = match serde_json::from_str::<Value>(strip_byte_order_mark(&text)) {
        // JSON null is valid syntax but cannot be tool arguments; like malformed JSON it falls
        // back to an empty object and the tool schema decides what follows.
        Ok(Value::Null) => "TypeError",
        Ok(value) => return value,
        Err(_) => "SyntaxError",
    };
    warn_and_recover_malformed_tool_input(
        error_type,
        options,
        InputContext::Length(zc_json::utf16::len(&text)),
    );
    // The AI SDK already delivered the final tool call; raising invalid_model_response here
    // would escalate an argument error into a failure of the whole model request. A strict
    // parse failure only degrades to an empty object.
    Value::Object(Map::new())
}

enum InputContext {
    Length(usize),
    NullType,
}

fn warn_and_recover_malformed_tool_input(
    parse_error_type: &str,
    options: &NormalizeModelToolInputOptions,
    input_context: InputContext,
) {
    let Some(logger) = &options.logger else {
        return;
    };
    let mut extra = Map::new();
    match input_context {
        InputContext::Length(length) => {
            extra.insert("inputLength".into(), json!(length));
        }
        InputContext::NullType => {
            extra.insert("inputType".into(), json!("null"));
        }
    }
    extra.insert("parseErrorType".into(), json!(parse_error_type));
    extra.insert("recovery".into(), json!("empty_object"));
    extra.insert("source".into(), json!(options.source.as_str()));
    if let Some(tool_name) = &options.tool_name {
        extra.insert("toolName".into(), json!(tool_name));
    }
    let context = LogContext {
        event: Some("model.tool_input.normalize_failed".into()),
        module: Some("adapters.model.tool-input-normalization".into()),
        status: Some(LogStatus::Failed),
        extra,
        ..LogContext::default()
    };
    logger.warn("Model tool input JSON normalization failed", Some(&context));
}

fn strip_byte_order_mark(input: &str) -> &str {
    input.strip_prefix('\u{FEFF}').unwrap_or(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> NormalizeModelToolInputOptions {
        NormalizeModelToolInputOptions {
            logger: None,
            source: ToolInputSource::StreamText,
            tool_name: None,
        }
    }

    #[test]
    fn recovers_null_empty_and_malformed_inputs() {
        let cases = [
            (ModelToolInput::Undefined, json!({})),
            (ModelToolInput::Value(Value::Null), json!({})),
            (ModelToolInput::Text(String::new()), json!({})),
            (ModelToolInput::Text("null".into()), json!({})),
            (ModelToolInput::Text("{bad".into()), json!({})),
            (
                ModelToolInput::Text("\u{FEFF}{\"a\":1}".into()),
                json!({"a": 1}),
            ),
            (ModelToolInput::Value(json!([1])), json!([1])),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_model_tool_input(input.clone(), &options()),
                expected,
                "{input:?}"
            );
        }
    }
}
