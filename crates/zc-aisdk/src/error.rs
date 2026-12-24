//! The error kinds of the AI SDK that ZCodium's adapters match on.
//!
//! Ports the error classes of `@ai-sdk/provider` 3.0.x (`APICallError`, `EmptyResponseBodyError`,
//! `InvalidArgumentError`, `InvalidPromptError`, `InvalidResponseDataError`, `JSONParseError`,
//! `TypeValidationError`, `UnsupportedFunctionalityError`) and of `ai` 6.0.193 (`RetryError`,
//! `NoSuchToolError`, `InvalidToolInputError`, `NoOutputGeneratedError`, `NoObjectGeneratedError`,
//! `MissingToolResultsError`, `InvalidDataContentError`), with the same `name` and the same
//! message text. One enum replaces the class hierarchy; `APICallError.isInstance(e)` is
//! `matches!(e, AiError::ApiCall(_))`.
//!
//! Differences from the TypeScript classes:
//! - An abort is `AiError::Cancelled(reason)` (the `AbortError` DOMException of `fetch`); it is
//!   never wrapped and never retried, as `isAbortError` decides in the SDK.
//! - Errors that ZCodium's own `fetch` wrappers throw (`ProviderBusinessError`, TLS failures) travel
//!   unchanged as `AiError::Custom`, downcastable with [`AiError::downcast_custom`]. The SDK passes
//!   such errors through untouched, and so does this crate.
//! - A stream `error` part whose payload is not an `Error` (the OpenAI-compatible provider emits
//!   the provider's error message string) is `AiError::Value`.
//! - The `cause` of `JSONParseError` is node's message of `JSON.parse`, as recorded under
//!   v26.15.0 (24.14.0 is not measured); its JSON (`to_json`) leaves the cause out.

use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_rt::CancelReason;

/// The `AI_APICallError` of `@ai-sdk/provider`: a failed or unusable HTTP call.
#[derive(Debug, Clone)]
pub struct ApiCallError {
    /// The message (the provider's error message, or the status text).
    pub message: String,
    /// The URL that was called.
    pub url: String,
    /// The request body as JSON (`requestBodyValues`).
    pub request_body_values: Value,
    /// The HTTP status, when a response arrived.
    pub status_code: Option<u16>,
    /// The response headers (lowercase names, in `Headers` iteration order).
    pub response_headers: Option<Vec<(String, String)>>,
    /// The response body text, when it was read.
    pub response_body: Option<String>,
    /// Whether a retry may succeed (408, 409, 429 and 5xx by default; network failures).
    pub is_retryable: bool,
    /// The parsed error body (`data`), when the provider's error schema matched.
    pub data: Option<Value>,
    /// The underlying error.
    pub cause: Option<Box<AiError>>,
    /// The response body as a parsed value, where the SDK passes the parsed object instead of
    /// the text (the OpenAI responses model's `response.error` case); printed in place of
    /// `response_body` when set.
    pub response_body_value: Option<Value>,
}

impl ApiCallError {
    /// An error with the SDK's default `isRetryable` rule for `status_code`.
    pub fn new(
        message: impl Into<String>,
        url: impl Into<String>,
        request_body_values: Value,
    ) -> Self {
        ApiCallError {
            message: message.into(),
            url: url.into(),
            request_body_values,
            status_code: None,
            response_headers: None,
            response_body: None,
            is_retryable: false,
            data: None,
            cause: None,
            response_body_value: None,
        }
    }

    /// The default `isRetryable` of the constructor: 408, 409, 429 or 500 and above.
    pub fn default_retryable(status_code: Option<u16>) -> bool {
        matches!(status_code, Some(code) if code == 408 || code == 409 || code == 429 || code >= 500)
    }

    /// This error as an [`AiError`].
    pub fn into_error(self) -> AiError {
        AiError::ApiCall(Box::new(self))
    }

    /// The response headers as a JSON object (lowercase names).
    pub fn response_headers_json(&self) -> Option<Value> {
        self.response_headers
            .as_ref()
            .map(|headers| headers_to_json(headers))
    }

    /// A response header by lowercase name.
    pub fn response_header(&self, name: &str) -> Option<&str> {
        self.response_headers
            .as_ref()?
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Why a [`RetryError`] gave up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryReason {
    /// Every allowed attempt failed with a retryable error.
    MaxRetriesExceeded,
    /// A later attempt failed with an error that is not retryable.
    ErrorNotRetryable,
    /// The call was aborted between attempts.
    Abort,
}

impl RetryReason {
    /// The string of the TypeScript `reason` field.
    pub fn as_str(self) -> &'static str {
        match self {
            RetryReason::MaxRetriesExceeded => "maxRetriesExceeded",
            RetryReason::ErrorNotRetryable => "errorNotRetryable",
            RetryReason::Abort => "abort",
        }
    }
}

/// The `AI_RetryError` of `ai`: every attempt of a retried call failed.
#[derive(Debug, Clone)]
pub struct RetryError {
    /// `Failed after N attempts. Last error: ...` or the non-retryable variant.
    pub message: String,
    /// Why the retries stopped.
    pub reason: RetryReason,
    /// The error of every attempt, oldest first.
    pub errors: Vec<AiError>,
}

impl RetryError {
    /// `lastError`: the error of the final attempt.
    pub fn last_error(&self) -> Option<&AiError> {
        self.errors.last()
    }
}

/// Every error this crate returns or puts into a stream `error` part.
#[derive(Debug, Clone)]
pub enum AiError {
    /// The abort signal fired (never a failure, never retried).
    Cancelled(CancelReason),
    /// `AI_APICallError` (boxed: it is the largest error).
    ApiCall(Box<ApiCallError>),
    /// `AI_RetryError`.
    Retry(RetryError),
    /// `AI_EmptyResponseBodyError`.
    EmptyResponseBody,
    /// `AI_InvalidArgumentError` (`argument` for provider errors, `parameter` for `ai` errors).
    InvalidArgument {
        /// The argument or parameter name.
        argument: String,
        /// The message.
        message: String,
        /// The rejected value, when `ai` reports it.
        value: Option<Box<Value>>,
        /// The underlying validation error, when there is one.
        cause: Option<Box<AiError>>,
    },
    /// `AI_InvalidPromptError`; the message already carries the `Invalid prompt: ` prefix.
    InvalidPrompt {
        /// The full message.
        message: String,
    },
    /// `AI_InvalidResponseDataError`.
    InvalidResponseData {
        /// The offending data.
        data: Value,
        /// The message.
        message: String,
    },
    /// `AI_JSONParseError`.
    JsonParse {
        /// The text that did not parse.
        text: String,
        /// The parser's message (the `cause`).
        cause: String,
    },
    /// `AI_TypeValidationError`.
    TypeValidation {
        /// The value that failed validation.
        value: Value,
        /// The validator's message (the `cause`, a zod error message).
        cause: String,
    },
    /// `AI_UnsupportedFunctionalityError`.
    UnsupportedFunctionality {
        /// The functionality.
        functionality: String,
    },
    /// `AI_NoSuchToolError`.
    NoSuchTool {
        /// The tool the model called.
        tool_name: String,
        /// The tools that exist (`None` when no tools were given).
        available_tools: Option<Vec<String>>,
    },
    /// `AI_InvalidToolInputError`.
    InvalidToolInput {
        /// The tool.
        tool_name: String,
        /// The raw input text.
        tool_input: String,
        /// The parse or validation error.
        cause: Box<AiError>,
    },
    /// `AI_NoOutputGeneratedError`.
    NoOutputGenerated {
        /// The message.
        message: String,
    },
    /// `AI_NoObjectGeneratedError`.
    NoObjectGenerated {
        /// The message.
        message: String,
        /// The generated text.
        text: Option<String>,
        /// The parse or validation error.
        cause: Option<Box<AiError>>,
    },
    /// `AI_MissingToolResultsError`.
    MissingToolResults {
        /// The tool calls without results.
        tool_call_ids: Vec<String>,
    },
    /// `AI_InvalidDataContentError` (and the anonymous `InvalidDataContentError` of data URLs).
    InvalidDataContent {
        /// The message.
        message: String,
    },
    /// A plain `Error` thrown by the SDK with only a message.
    Message(String),
    /// An error thrown by a `fetch` wrapper or a tool, passed through unchanged.
    Custom(Arc<dyn std::error::Error + Send + Sync + 'static>),
    /// A non-`Error` value used as an error (a stream `error` part's payload).
    Value(Value),
}

impl AiError {
    /// The `name` property of the TypeScript error.
    pub fn name(&self) -> String {
        match self {
            AiError::Cancelled(_) => "AbortError".into(),
            AiError::ApiCall(_) => "AI_APICallError".into(),
            AiError::Retry(_) => "AI_RetryError".into(),
            AiError::EmptyResponseBody => "AI_EmptyResponseBodyError".into(),
            AiError::InvalidArgument { .. } => "AI_InvalidArgumentError".into(),
            AiError::InvalidPrompt { .. } => "AI_InvalidPromptError".into(),
            AiError::InvalidResponseData { .. } => "AI_InvalidResponseDataError".into(),
            AiError::JsonParse { .. } => "AI_JSONParseError".into(),
            AiError::TypeValidation { .. } => "AI_TypeValidationError".into(),
            AiError::UnsupportedFunctionality { .. } => "AI_UnsupportedFunctionalityError".into(),
            AiError::NoSuchTool { .. } => "AI_NoSuchToolError".into(),
            AiError::InvalidToolInput { .. } => "AI_InvalidToolInputError".into(),
            AiError::NoOutputGenerated { .. } => "AI_NoOutputGeneratedError".into(),
            AiError::NoObjectGenerated { .. } => "AI_NoObjectGeneratedError".into(),
            AiError::MissingToolResults { .. } => "AI_MissingToolResultsError".into(),
            AiError::InvalidDataContent { .. } => "AI_InvalidDataContentError".into(),
            AiError::Message(_) => "Error".into(),
            AiError::Custom(error) => custom_name(error.as_ref()),
            AiError::Value(_) => "Error".into(),
        }
    }

    /// The `message` property of the TypeScript error.
    pub fn message(&self) -> String {
        match self {
            AiError::Cancelled(reason) => reason.to_string(),
            AiError::ApiCall(error) => error.message.clone(),
            AiError::Retry(error) => error.message.clone(),
            AiError::EmptyResponseBody => "Empty response body".into(),
            AiError::InvalidArgument { message, .. } => message.clone(),
            AiError::InvalidPrompt { message } => message.clone(),
            AiError::InvalidResponseData { message, .. } => message.clone(),
            AiError::JsonParse { text, cause } => {
                format!("JSON parsing failed: Text: {text}.\nError message: {cause}")
            }
            AiError::TypeValidation { value, cause } => format!(
                "Type validation failed: Value: {}.\nError message: {cause}",
                zc_json::stringify::to_string(value)
            ),
            AiError::UnsupportedFunctionality { functionality } => {
                format!("'{functionality}' functionality not supported.")
            }
            AiError::NoSuchTool {
                tool_name,
                available_tools,
            } => match available_tools {
                None => format!(
                    "Model tried to call unavailable tool '{tool_name}'. No tools are available."
                ),
                Some(tools) => format!(
                    "Model tried to call unavailable tool '{tool_name}'. Available tools: {}.",
                    tools.join(", ")
                ),
            },
            AiError::InvalidToolInput {
                tool_name, cause, ..
            } => {
                format!("Invalid input for tool {tool_name}: {}", cause.message())
            }
            AiError::NoOutputGenerated { message } => message.clone(),
            AiError::NoObjectGenerated { message, .. } => message.clone(),
            AiError::MissingToolResults { tool_call_ids } => format!(
                "Tool result{} missing for tool call{} {}.",
                if tool_call_ids.len() > 1 {
                    "s are"
                } else {
                    " is"
                },
                if tool_call_ids.len() > 1 { "s" } else { "" },
                tool_call_ids.join(", ")
            ),
            AiError::InvalidDataContent { message } => message.clone(),
            AiError::Message(message) => message.clone(),
            AiError::Custom(error) => error.to_string(),
            AiError::Value(value) => get_error_message_of_value(value),
        }
    }

    /// `isAbortError`: the cancellation case.
    pub fn is_abort(&self) -> bool {
        matches!(self, AiError::Cancelled(_))
    }

    /// `APICallError.isInstance(e) && e.isRetryable`.
    pub fn is_retryable_api_call(&self) -> bool {
        matches!(self, AiError::ApiCall(error) if error.is_retryable)
    }

    /// The custom error as `T`, when this is a pass-through error of that type.
    pub fn downcast_custom<T: std::error::Error + 'static>(&self) -> Option<&T> {
        match self {
            AiError::Custom(error) => error.downcast_ref::<T>(),
            _ => None,
        }
    }

    /// Wraps an error of a `fetch` wrapper or tool.
    pub fn custom(error: impl std::error::Error + Send + Sync + 'static) -> AiError {
        AiError::Custom(Arc::new(error))
    }

    /// The JSON form used by the differential tests: `name`, `message`, then the fields the
    /// adapters inspect, in a fixed order (the order of `ERROR_KEYS` in `lanes/m1/probe_compat.mjs`).
    /// A `Value` error is the value itself.
    pub fn to_json(&self) -> Value {
        if let AiError::Value(value) = self {
            return value.clone();
        }
        let mut out = Map::new();
        out.insert("name".into(), Value::String(self.name()));
        out.insert("message".into(), Value::String(self.message()));
        match self {
            AiError::ApiCall(error) => {
                if let Some(code) = error.status_code {
                    out.insert("statusCode".into(), json!(code));
                }
                out.insert("isRetryable".into(), Value::Bool(error.is_retryable));
                out.insert("url".into(), Value::String(error.url.clone()));
                out.insert(
                    "requestBodyValues".into(),
                    error.request_body_values.clone(),
                );
                if let Some(headers) = error.response_headers_json() {
                    out.insert("responseHeaders".into(), headers);
                }
                if let Some(body) = &error.response_body_value {
                    out.insert("responseBody".into(), body.clone());
                } else if let Some(body) = &error.response_body {
                    out.insert("responseBody".into(), Value::String(body.clone()));
                }
                if let Some(data) = &error.data {
                    out.insert("data".into(), data.clone());
                }
                if let Some(cause) = &error.cause {
                    out.insert("cause".into(), cause.to_json());
                }
            }
            AiError::Retry(error) => {
                out.insert("reason".into(), Value::String(error.reason.as_str().into()));
                out.insert(
                    "errors".into(),
                    Value::Array(error.errors.iter().map(AiError::to_json).collect()),
                );
            }
            AiError::InvalidArgument {
                argument,
                value,
                cause,
                ..
            } => {
                if let Some(value) = value {
                    out.insert("value".into(), (**value).clone());
                }
                out.insert("argument".into(), Value::String(argument.clone()));
                if let Some(cause) = cause {
                    out.insert("cause".into(), cause.to_json());
                }
            }
            AiError::InvalidResponseData { data, .. } => {
                out.insert("data".into(), data.clone());
            }
            AiError::JsonParse { text, .. } => {
                out.insert("text".into(), Value::String(text.clone()));
            }
            AiError::TypeValidation { value, cause } => {
                out.insert("value".into(), value.clone());
                out.insert(
                    "cause".into(),
                    json!({ "name": "ZodError", "message": cause }),
                );
            }
            AiError::UnsupportedFunctionality { functionality } => {
                out.insert("functionality".into(), Value::String(functionality.clone()));
            }
            AiError::NoSuchTool {
                tool_name,
                available_tools,
            } => {
                out.insert("toolName".into(), Value::String(tool_name.clone()));
                if let Some(tools) = available_tools {
                    out.insert("availableTools".into(), json!(tools));
                }
            }
            AiError::InvalidToolInput {
                tool_name,
                tool_input,
                cause,
            } => {
                out.insert("toolName".into(), Value::String(tool_name.clone()));
                out.insert("toolInput".into(), Value::String(tool_input.clone()));
                out.insert("cause".into(), cause.to_json());
            }
            AiError::NoObjectGenerated { text, cause, .. } => {
                if let Some(text) = text {
                    out.insert("text".into(), Value::String(text.clone()));
                }
                if let Some(cause) = cause {
                    out.insert("cause".into(), cause.to_json());
                }
            }
            _ => {}
        }
        Value::Object(out)
    }
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for AiError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AiError::ApiCall(error) => error
                .cause
                .as_deref()
                .map(|cause| cause as &(dyn std::error::Error + 'static)),
            AiError::Custom(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

impl From<zc_rt::RtError> for AiError {
    fn from(error: zc_rt::RtError) -> Self {
        match error {
            zc_rt::RtError::Cancelled(reason) => AiError::Cancelled(reason),
            other => AiError::Message(other.to_string()),
        }
    }
}

/// `getErrorMessage` of `@ai-sdk/provider` for an error that is not an `Error`.
pub fn get_error_message_of_value(value: &Value) -> String {
    match value {
        Value::Null => "unknown error".into(),
        Value::String(text) => text.clone(),
        other => zc_json::stringify::to_string(other),
    }
}

/// The `name` of a pass-through error: the last path segment of its Rust type name is not
/// visible through `dyn Error`, so the `Display` prefix before `": "` is not used either; a
/// custom error that wants a TypeScript name implements [`NamedError`].
fn custom_name(error: &(dyn std::error::Error + Send + Sync + 'static)) -> String {
    if let Some(named) = error.downcast_ref::<NamedError>() {
        return named.name.clone();
    }
    "Error".into()
}

/// A plain error with a TypeScript `name` and `message` (an `Error` whose `name` was set), for
/// `fetch` wrappers and tools that have no richer error type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedError {
    /// The `name` property.
    pub name: String,
    /// The `message` property.
    pub message: String,
}

impl NamedError {
    /// A named error.
    pub fn new(name: impl Into<String>, message: impl Into<String>) -> Self {
        NamedError {
            name: name.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for NamedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for NamedError {}

/// Response headers as a JSON object.
pub(crate) fn headers_to_json(headers: &[(String, String)]) -> Value {
    let mut map = Map::new();
    for (name, value) in headers {
        map.insert(name.clone(), Value::String(value.clone()));
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_call_error_default_retryable_rule() {
        let cases = [
            (None, false),
            (Some(400), false),
            (Some(408), true),
            (Some(409), true),
            (Some(429), true),
            (Some(499), false),
            (Some(500), true),
            (Some(529), true),
        ];
        for (code, expected) in cases {
            assert_eq!(ApiCallError::default_retryable(code), expected, "{code:?}");
        }
    }

    #[test]
    fn messages_match_the_sdk_texts() {
        let tool = AiError::NoSuchTool {
            tool_name: "nope".into(),
            available_tools: Some(vec!["read".into(), "write".into()]),
        };
        assert_eq!(
            tool.message(),
            "Model tried to call unavailable tool 'nope'. Available tools: read, write."
        );
        let none = AiError::NoSuchTool {
            tool_name: "x".into(),
            available_tools: None,
        };
        assert_eq!(
            none.message(),
            "Model tried to call unavailable tool 'x'. No tools are available."
        );
        let parse = AiError::JsonParse {
            text: "{bad".into(),
            cause: "oops".into(),
        };
        assert_eq!(
            parse.message(),
            "JSON parsing failed: Text: {bad.\nError message: oops"
        );
        let validation = AiError::TypeValidation {
            value: json!({"a": 1}),
            cause: "c".into(),
        };
        assert_eq!(
            validation.message(),
            "Type validation failed: Value: {\"a\":1}.\nError message: c"
        );
        let unsupported = AiError::UnsupportedFunctionality {
            functionality: "topK".into(),
        };
        assert_eq!(unsupported.message(), "'topK' functionality not supported.");
        let missing = AiError::MissingToolResults {
            tool_call_ids: vec!["a".into()],
        };
        assert_eq!(missing.message(), "Tool result is missing for tool call a.");
        let missing2 = AiError::MissingToolResults {
            tool_call_ids: vec!["a".into(), "b".into()],
        };
        assert_eq!(
            missing2.message(),
            "Tool results are missing for tool calls a, b."
        );
        assert_eq!(AiError::Value(Value::Null).message(), "unknown error");
        assert_eq!(AiError::Value(json!({"x": 1})).message(), "{\"x\":1}");
    }

    #[test]
    fn custom_errors_pass_through_and_downcast() {
        let error = AiError::custom(NamedError::new("ProviderBusinessError", "Quota exceeded"));
        assert_eq!(error.name(), "ProviderBusinessError");
        assert_eq!(error.message(), "Quota exceeded");
        assert_eq!(
            error
                .downcast_custom::<NamedError>()
                .map(|e| e.name.as_str()),
            Some("ProviderBusinessError")
        );
        assert_eq!(
            zc_json::stringify::to_string(&error.to_json()),
            r#"{"name":"ProviderBusinessError","message":"Quota exceeded"}"#
        );
    }
}
