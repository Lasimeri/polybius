//! Port of `packages/shared/src/errors.ts`: normalising unknown errors for display, and the
//! message patterns that classify workspace agent failures.
//!
//! Differences from the TypeScript:
//! - An `unknown` error is a JSON value here (JSON-RPC error objects, nested `{ error: ... }`
//!   envelopes, strings, numbers). A JavaScript `Error` instance has no JSON form; its branch of
//!   `normalizeUnknownError` is [`normalize_error_instance`], which callers use for their typed
//!   Rust errors. `undefined` has no JSON form either, so [`stringify_unknown_value`] never
//!   returns `"undefined"` for an input, but the comparison with `"undefined"` stays (a message
//!   that is the string `"undefined"` still falls back to the whole object).
//! - This file also holds [`SharedError`], the error enum of the crate (docs/PORTING.md
//!   section 6: the crate has no `error.rs`, and this is the file the TypeScript errors live
//!   in).

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_rt::CancelReason;
use zc_schema::SchemaError;

/// The error enum of `zc-shared`.
#[derive(Debug, Clone, PartialEq)]
pub enum SharedError {
    /// The work was cancelled; never logged or shown as a failure.
    Cancelled(CancelReason),
    /// A plain `throw new Error(message)` (or a TypeScript error class without a Rust type of its
    /// own): the class name and the message, which reaches the model and the user unchanged.
    Error {
        /// The class name (`"Error"`, `"TypeError"`, ...).
        name: String,
        /// The message text.
        message: String,
    },
    /// A schema rejected a value (zod's `ZodError`). Boxed, like `Api`, so every
    /// `Result<_, SharedError>` stays small (clippy `result_large_err`).
    Schema(Box<SchemaError>),
    /// A failed API request (`ApiError` of `api.ts`).
    Api(Box<crate::api::ApiError>),
}

impl SharedError {
    /// `new Error(message)`.
    pub fn message(message: impl Into<String>) -> SharedError {
        SharedError::Error {
            name: "Error".to_owned(),
            message: message.into(),
        }
    }

    /// True for the `Cancelled` case.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, SharedError::Cancelled(_))
    }
}

impl fmt::Display for SharedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SharedError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            SharedError::Error { message, .. } => f.write_str(message),
            SharedError::Schema(error) => error.fmt(f),
            SharedError::Api(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SharedError {}

impl From<SchemaError> for SharedError {
    fn from(error: SchemaError) -> Self {
        SharedError::Schema(Box::new(error))
    }
}

impl From<CancelReason> for SharedError {
    fn from(reason: CancelReason) -> Self {
        SharedError::Cancelled(reason)
    }
}

impl From<zc_rt::RtError> for SharedError {
    fn from(error: zc_rt::RtError) -> Self {
        match error {
            zc_rt::RtError::Cancelled(reason) => SharedError::Cancelled(reason),
            other => SharedError::message(other.to_string()),
        }
    }
}

fn normalize_error_code(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number_to_js_string(number)),
        _ => None,
    }
}

fn number_to_js_string(number: &serde_json::Number) -> String {
    match (number.as_i64(), number.as_u64()) {
        (Some(value), _) => value.to_string(),
        (None, Some(value)) => value.to_string(),
        _ => zc_json::number::to_js_string(number.as_f64().unwrap_or(f64::NAN)),
    }
}

fn get_error_candidate(error: &Value) -> &Value {
    let Some(inner) = error.get("error").filter(|inner| inner.is_object()) else {
        return error;
    };
    if inner.get("message").is_some() || inner.get("code").is_some() {
        inner
    } else {
        error
    }
}

/// A displayable error: message and optional code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedUnknownError {
    /// The message, never empty when the error had any content.
    pub message: String,
    /// The code (`"-32603"`, `"ENOENT"`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// The code of a file lock that timed out.
pub const ZCODE_FILE_LOCK_TIMEOUT_ERROR_CODE: &str = "ZCODE_FILE_LOCK_TIMEOUT";

/// `String(value)` for primitives and `JSON.stringify(value)` for objects and arrays.
pub fn stringify_unknown_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number_to_js_string(number),
        // Some protocol error objects carry cyclic references in JavaScript, so the original
        // swallows the serialization failure; a JSON value has no cycles and always serializes.
        Value::Array(_) | Value::Object(_) => zc_json::stringify::to_string(value),
    }
}

/// Normalises an error value (a JSON-RPC error, an `{ error: {...} }` envelope, a string, ...)
/// into a message and an optional code.
pub fn normalize_unknown_error(error: &Value) -> NormalizedUnknownError {
    let candidate = get_error_candidate(error);
    if candidate.is_object() || candidate.is_array() {
        let code = candidate.get("code").and_then(normalize_error_code);
        let message = match candidate.get("message") {
            Some(message) => stringify_unknown_value(message),
            None => stringify_unknown_value(candidate),
        };
        return NormalizedUnknownError {
            message: if message != "undefined" && !message.is_empty() {
                message
            } else {
                stringify_unknown_value(candidate)
            },
            code,
        };
    }
    NormalizedUnknownError {
        message: stringify_unknown_value(candidate),
        code: None,
    }
}

/// The `instanceof Error` branch of `normalizeUnknownError`: some runtimes leave
/// `Error.message` empty, so the message falls back from message to name to `String(error)`
/// (which is empty when both are), so the front end always gets displayable text.
pub fn normalize_error_instance(
    message: &str,
    name: &str,
    code: Option<&Value>,
) -> NormalizedUnknownError {
    let text = if !message.is_empty() {
        message.to_owned()
    } else if !name.is_empty() {
        name.to_owned()
    } else {
        String::new()
    };
    NormalizedUnknownError {
        message: text,
        code: code.and_then(normalize_error_code),
    }
}

/// True when the error carries [`ZCODE_FILE_LOCK_TIMEOUT_ERROR_CODE`], directly or wrapped.
pub fn is_zcode_file_lock_timeout_error(error: &Value) -> bool {
    normalize_unknown_error(error).code.as_deref() == Some(ZCODE_FILE_LOCK_TIMEOUT_ERROR_CODE)
}

/// The message patterns of workspace ZCode agent warm-up errors that must not be retried
/// automatically.
///
/// They stand for deterministic configuration, installation or authentication problems that do
/// not improve with retries. They also decide the MCP fallback: a match does not fall back to
/// running without MCP, because the error has nothing to do with MCP.
pub const NON_RETRYABLE_WORKSPACE_PREPARE_ERROR_PATTERNS: [&str; 15] = [
    "binary 未找到",
    "未正确安装",
    "binary not found",
    "not installed",
    "initialize 前进程已退出",
    "initialize 超时",
    "进程启动失败",
    "optional dependency was not installed",
    "Cannot find package '@openai/codex-",
    "Missing optional dependency @openai/codex-",
    "Missing Codex runtime files",
    "Gemini API key is missing or not configured",
    "Please fix the configuration file(s)",
    "Expected property name or '}' in JSON",
    "已暂停自动重试",
];

/// Further error patterns that must not fall back to running without MCP.
///
/// A `session/new` timeout means the agent itself is stuck starting or logging in; it has
/// nothing to do with MCP, and falling back does not help.
pub const NON_MCP_FALLBACK_EXTRA_ERROR_PATTERNS: [&str; 1] = ["session/new 超时"];

const OPENCODE_RUNTIME_CRASH_ERROR_PATTERNS: [&str; 6] = [
    "opencode runtime 崩溃",
    "opencode runtime crashed",
    "bun has crashed",
    "segmentation fault",
    "panic(main thread)",
    "code=3221226505",
];

fn contains_any_lowercase(message: &str, patterns: &[&str]) -> bool {
    let normalized_message = message.to_lowercase();
    patterns
        .iter()
        .any(|pattern| normalized_message.contains(&pattern.to_lowercase()))
}

/// Whether the error message stands for a deterministic failure, after which the workspace
/// ZCode agent warm-up must not be retried automatically.
pub fn is_non_retryable_workspace_prepare_error(error_message: &str) -> bool {
    contains_any_lowercase(
        error_message,
        &NON_RETRYABLE_WORKSPACE_PREPARE_ERROR_PATTERNS,
    )
}

/// Whether OpenCode hit a Bun or runtime crash.
///
/// Unlike a missing configuration, rebuilding the process soon may recover, but repeated crashes
/// should stop the automatic retries, so the UI does not show only a generic "connection closed"
/// and drag the user through a pointless 5/5 wait.
pub fn is_open_code_runtime_crash_error(error_message: &str) -> bool {
    contains_any_lowercase(error_message, &OPENCODE_RUNTIME_CRASH_ERROR_PATTERNS)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const LIMIT: &str = "Internal error: You've hit your limit · resets 9pm (Asia/Shanghai)";

    // From test/errors.test.ts.
    #[test]
    fn extracts_code_and_message_from_plain_json_rpc_errors() {
        assert_eq!(
            normalize_unknown_error(&json!({"code": -32603, "message": LIMIT})),
            NormalizedUnknownError {
                message: LIMIT.to_owned(),
                code: Some("-32603".to_owned())
            }
        );
    }

    #[test]
    fn unwraps_nested_error_envelopes() {
        assert_eq!(
            normalize_unknown_error(&json!({
                "jsonrpc": "2.0",
                "error": {"code": -32603, "message": LIMIT}
            })),
            NormalizedUnknownError {
                message: LIMIT.to_owned(),
                code: Some("-32603".to_owned())
            }
        );
    }

    #[test]
    fn matches_bun_crash_signatures_only() {
        assert!(is_open_code_runtime_crash_error(
            "oh no: Bun has crashed. Segmentation fault"
        ));
        assert!(is_open_code_runtime_crash_error(
            "[ZCode Agent] opencode runtime 崩溃 (code=3221226505)"
        ));
        assert!(!is_open_code_runtime_crash_error(
            "ZCode Agent connection closed"
        ));
    }

    #[test]
    fn matches_direct_and_wrapped_lock_timeout_codes() {
        assert!(is_zcode_file_lock_timeout_error(
            &json!({"code": ZCODE_FILE_LOCK_TIMEOUT_ERROR_CODE})
        ));
        assert!(is_zcode_file_lock_timeout_error(&json!({
            "error": {"code": ZCODE_FILE_LOCK_TIMEOUT_ERROR_CODE, "message": "lock timeout"}
        })));
        assert!(!is_zcode_file_lock_timeout_error(
            &json!({"code": "EEXIST"})
        ));
    }

    #[test]
    fn falls_back_through_message_and_whole_value() {
        let cases = [
            (json!("plain"), "plain", None),
            (json!(null), "null", None),
            (json!(12.5), "12.5", None),
            (json!({"message": ""}), r#"{"message":""}"#, None),
            (
                json!({"message": "undefined"}),
                r#"{"message":"undefined"}"#,
                None,
            ),
            (json!({"message": {"a": 1}}), r#"{"a":1}"#, None),
            (json!({"code": true}), r#"{"code":true}"#, None),
            (json!({"error": {"x": 1}}), r#"{"error":{"x":1}}"#, None),
            (
                json!({"error": "text", "code": 5}),
                r#"{"error":"text","code":5}"#,
                Some("5"),
            ),
        ];
        for (value, message, code) in cases {
            let normalized = normalize_unknown_error(&value);
            assert_eq!(normalized.message, message, "{value}");
            assert_eq!(normalized.code.as_deref(), code, "{value}");
        }
        assert_eq!(
            normalize_error_instance("", "TypeError", Some(&json!("E1"))),
            NormalizedUnknownError {
                message: "TypeError".to_owned(),
                code: Some("E1".to_owned())
            }
        );
    }

    #[test]
    fn classifies_workspace_prepare_errors_case_insensitively() {
        assert!(is_non_retryable_workspace_prepare_error(
            "Gemini API KEY is missing or not configured"
        ));
        assert!(is_non_retryable_workspace_prepare_error(
            "codex binary 未找到"
        ));
        assert!(!is_non_retryable_workspace_prepare_error(
            "connection reset"
        ));
    }
}
