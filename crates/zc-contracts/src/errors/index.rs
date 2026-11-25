//! Port of `apps/zcode-cli/packages/contracts/src/errors/index.ts`: the core error types of the
//! agent loop.
//!
//! Differences from the TypeScript:
//! - `CoreErrorType` (an `as const` object plus the union of its values) is an enum whose
//!   variants carry the wire strings.
//! - `CoreError extends Error` is a struct implementing `std::error::Error`; `cause` is the
//!   error's `source()`. `isCoreError(unknown)` downcasts a `dyn Error`.
//! - `timestamp: Date` is milliseconds since the epoch, read from the system clock when the
//!   error is created (the TypeScript factory calls `new Date()` and takes no clock either).
//! - A context entry whose value is `undefined` in the TypeScript (`permissionDenied` without a
//!   reason) is left out of the map, which is how it appears once serialized.
//! - Added for the Rust side (PORTING.md section 6, the crate's error enum lives in the file the
//!   TypeScript errors live in): [`ContractsError`], what the throwing functions of this crate
//!   return (a `ZodError` from `schema.parse`, or a plain `Error`), and [`parse_as`], the
//!   `schema.parse(input) as T` of those functions.

use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::Schema;

/// The error of the throwing functions of `zc-contracts` that are not ports (ports return
/// `interfaces::session_port::PortError`).
#[derive(Debug, Clone, PartialEq)]
pub enum ContractsError {
    /// A schema rejected the value: the `ZodError` that `schema.parse(...)` throws. `Display`
    /// is `ZodError.message`.
    Schema(zc_schema::zod3::SchemaError),
    /// A plain `Error` thrown with this message.
    Failed(String),
}

impl fmt::Display for ContractsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContractsError::Schema(error) => write!(f, "{error}"),
            ContractsError::Failed(message) => f.write_str(message),
        }
    }
}

impl Error for ContractsError {}

impl From<zc_schema::zod3::SchemaError> for ContractsError {
    fn from(error: zc_schema::zod3::SchemaError) -> Self {
        ContractsError::Schema(error)
    }
}

/// `schema.parse(input) as T`: validates with zod 3 semantics, then deserializes the parsed
/// output. A value the schema accepts but `T` cannot hold (an integer beyond `i64`, which zod's
/// `.int()` allows) is a [`ContractsError::Failed`] with serde's message.
pub fn parse_as<T: DeserializeOwned>(schema: &Schema, input: &Value) -> Result<T, ContractsError> {
    let parsed = zc_schema::zod3::parse(schema, input)?;
    serde_json::from_value(parsed).map_err(|error| ContractsError::Failed(error.to_string()))
}

/// The error types of the agent loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CoreErrorType {
    // Session errors
    #[serde(rename = "session_not_found")]
    SessionNotFound,
    #[serde(rename = "session_already_exists")]
    SessionAlreadyExists,
    #[serde(rename = "session_corrupted")]
    SessionCorrupted,

    // Turn errors
    #[serde(rename = "turn_not_found")]
    TurnNotFound,
    #[serde(rename = "turn_in_progress")]
    TurnInProgress,
    #[serde(rename = "invalid_turn_phase")]
    InvalidTurnPhase,
    #[serde(rename = "turn_cancelled")]
    TurnCancelled,

    // Model errors
    #[serde(rename = "model_error")]
    ModelError,
    #[serde(rename = "model_timeout")]
    ModelTimeout,
    #[serde(rename = "model_rate_limited")]
    ModelRateLimited,
    #[serde(rename = "model_context_exceeded")]
    ModelContextExceeded,

    // Tool errors
    #[serde(rename = "tool_not_found")]
    ToolNotFound,
    #[serde(rename = "tool_execution_failed")]
    ToolExecutionFailed,
    #[serde(rename = "tool_timeout")]
    ToolTimeout,
    #[serde(rename = "tool_cancelled")]
    ToolCancelled,
    #[serde(rename = "tool_max_calls")]
    ToolMaxCalls,
    #[serde(rename = "invalid_input")]
    InvalidInput,

    // Permission errors
    #[serde(rename = "permission_denied")]
    PermissionDenied,
    #[serde(rename = "permission_escalation")]
    PermissionEscalation,
    #[serde(rename = "permission_timeout")]
    PermissionTimeout,

    // State errors
    #[serde(rename = "invalid_state_transition")]
    InvalidStateTransition,
    #[serde(rename = "event_out_of_order")]
    EventOutOfOrder,
    #[serde(rename = "projection_corrupted")]
    ProjectionCorrupted,

    // System errors
    #[serde(rename = "storage_error")]
    StorageError,
    #[serde(rename = "configuration_error")]
    ConfigurationError,
    #[serde(rename = "cancelled")]
    Cancelled,
    #[serde(rename = "unknown_error")]
    UnknownError,
}

impl CoreErrorType {
    /// The wire string of the type.
    pub fn as_str(self) -> &'static str {
        match self {
            CoreErrorType::SessionNotFound => "session_not_found",
            CoreErrorType::SessionAlreadyExists => "session_already_exists",
            CoreErrorType::SessionCorrupted => "session_corrupted",
            CoreErrorType::TurnNotFound => "turn_not_found",
            CoreErrorType::TurnInProgress => "turn_in_progress",
            CoreErrorType::InvalidTurnPhase => "invalid_turn_phase",
            CoreErrorType::TurnCancelled => "turn_cancelled",
            CoreErrorType::ModelError => "model_error",
            CoreErrorType::ModelTimeout => "model_timeout",
            CoreErrorType::ModelRateLimited => "model_rate_limited",
            CoreErrorType::ModelContextExceeded => "model_context_exceeded",
            CoreErrorType::ToolNotFound => "tool_not_found",
            CoreErrorType::ToolExecutionFailed => "tool_execution_failed",
            CoreErrorType::ToolTimeout => "tool_timeout",
            CoreErrorType::ToolCancelled => "tool_cancelled",
            CoreErrorType::ToolMaxCalls => "tool_max_calls",
            CoreErrorType::InvalidInput => "invalid_input",
            CoreErrorType::PermissionDenied => "permission_denied",
            CoreErrorType::PermissionEscalation => "permission_escalation",
            CoreErrorType::PermissionTimeout => "permission_timeout",
            CoreErrorType::InvalidStateTransition => "invalid_state_transition",
            CoreErrorType::EventOutOfOrder => "event_out_of_order",
            CoreErrorType::ProjectionCorrupted => "projection_corrupted",
            CoreErrorType::StorageError => "storage_error",
            CoreErrorType::ConfigurationError => "configuration_error",
            CoreErrorType::Cancelled => "cancelled",
            CoreErrorType::UnknownError => "unknown_error",
        }
    }
}

/// A core error.
#[derive(Debug, Clone)]
pub struct CoreError {
    pub type_: CoreErrorType,
    pub code: String,
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
    pub context: Option<Map<String, Value>>,
    pub recoverable: bool,
    pub retryable: bool,
    /// Milliseconds since the epoch.
    pub timestamp: i64,
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for CoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| cause as &(dyn Error + 'static))
    }
}

/// The `options` of [`create_core_error`].
#[derive(Debug, Clone, Default)]
pub struct CreateCoreErrorOptions {
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
    pub context: Option<Map<String, Value>>,
    pub recoverable: Option<bool>,
    pub retryable: Option<bool>,
}

/// `createCoreError(type, message, options?)`: the code is the type in upper case; recoverable
/// and retryable default to false.
pub fn create_core_error(
    type_: CoreErrorType,
    message: &str,
    options: Option<CreateCoreErrorOptions>,
) -> CoreError {
    let options = options.unwrap_or_default();
    CoreError {
        type_,
        code: type_.as_str().to_uppercase(),
        message: message.to_string(),
        cause: options.cause,
        context: options.context,
        recoverable: options.recoverable.unwrap_or(false),
        retryable: options.retryable.unwrap_or(false),
        timestamp: now_ms(),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// `isCoreError(error)`.
pub fn is_core_error(error: &(dyn Error + 'static)) -> bool {
    error.downcast_ref::<CoreError>().is_some()
}

/// `isRetryable(error)`.
pub fn is_retryable(error: &CoreError) -> bool {
    error.retryable
}

/// `isRecoverable(error)`.
pub fn is_recoverable(error: &CoreError) -> bool {
    error.recoverable
}

fn context(entries: &[(&str, Value)]) -> Option<Map<String, Value>> {
    Some(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect(),
    )
}

/// `sessionNotFound(sessionId)`.
pub fn session_not_found(session_id: &str) -> CoreError {
    create_core_error(
        CoreErrorType::SessionNotFound,
        &format!("Session not found: {session_id}"),
        Some(CreateCoreErrorOptions {
            context: context(&[("sessionId", Value::from(session_id))]),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// `invalidTurnPhase(current, expected)`.
pub fn invalid_turn_phase(current: &str, expected: &[String]) -> CoreError {
    create_core_error(
        CoreErrorType::InvalidTurnPhase,
        &format!("Invalid turn phase: {current}"),
        Some(CreateCoreErrorOptions {
            context: context(&[
                ("current", Value::from(current)),
                ("expected", Value::from(expected.to_vec())),
            ]),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// `toolNotFound(toolName)`.
pub fn tool_not_found(tool_name: &str) -> CoreError {
    create_core_error(
        CoreErrorType::ToolNotFound,
        &format!("Tool not found: {tool_name}"),
        Some(CreateCoreErrorOptions {
            context: context(&[("toolName", Value::from(tool_name))]),
            recoverable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// `toolExecutionFailed(toolName, cause?)`.
pub fn tool_execution_failed(
    tool_name: &str,
    cause: Option<Arc<dyn Error + Send + Sync>>,
) -> CoreError {
    create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &format!("Tool execution failed: {tool_name}"),
        Some(CreateCoreErrorOptions {
            cause,
            context: context(&[("toolName", Value::from(tool_name))]),
            recoverable: Some(true),
            retryable: Some(true),
        }),
    )
}

/// `permissionDenied(toolName, reason?)`.
pub fn permission_denied(tool_name: &str, reason: Option<&str>) -> CoreError {
    let mut entries = vec![("toolName", Value::from(tool_name))];
    if let Some(reason) = reason {
        entries.push(("reason", Value::from(reason)));
    }
    create_core_error(
        CoreErrorType::PermissionDenied,
        &format!("Permission denied: {tool_name}"),
        Some(CreateCoreErrorOptions {
            context: context(&entries),
            recoverable: Some(true),
            retryable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_factory_sets_code_flags_and_time() {
        let error = create_core_error(CoreErrorType::ModelRateLimited, "slow down", None);
        assert_eq!(error.code, "MODEL_RATE_LIMITED");
        assert_eq!(error.to_string(), "slow down");
        assert!(!is_retryable(&error));
        assert!(!is_recoverable(&error));
        assert!(error.timestamp > 1_700_000_000_000);
        assert!(error.source().is_none());
        assert_eq!(
            serde_json::to_value(error.type_).expect("serializes"),
            json!("model_rate_limited")
        );
    }

    #[test]
    fn specific_creators_carry_message_context_and_flags() {
        let missing = session_not_found("sess_1");
        assert_eq!(missing.message, "Session not found: sess_1");
        assert_eq!(
            missing.context,
            json!({ "sessionId": "sess_1" }).as_object().cloned()
        );
        assert!(missing.recoverable);

        let phase = invalid_turn_phase("done", &["running".to_string()]);
        assert_eq!(phase.message, "Invalid turn phase: done");
        assert_eq!(
            phase.context,
            json!({ "current": "done", "expected": ["running"] })
                .as_object()
                .cloned()
        );

        let tool = tool_not_found("Read");
        assert_eq!(tool.message, "Tool not found: Read");
        assert!(!tool.recoverable);

        let cause: Arc<dyn Error + Send + Sync> = Arc::new(session_not_found("x"));
        let failed = tool_execution_failed("Bash", Some(cause));
        assert_eq!(failed.code, "TOOL_EXECUTION_FAILED");
        assert!(failed.retryable && failed.recoverable);
        assert_eq!(
            failed.source().map(ToString::to_string).as_deref(),
            Some("Session not found: x")
        );

        let denied = permission_denied("Write", Some("policy"));
        assert_eq!(denied.message, "Permission denied: Write");
        assert_eq!(
            denied.context,
            json!({ "toolName": "Write", "reason": "policy" })
                .as_object()
                .cloned()
        );
        assert!(denied.recoverable && !denied.retryable);
        assert_eq!(
            permission_denied("Write", None).context,
            json!({ "toolName": "Write" }).as_object().cloned()
        );
    }

    #[test]
    fn core_errors_are_recognised_behind_dyn_error() {
        let error = tool_not_found("Read");
        assert!(is_core_error(&error));
        let io = std::io::Error::other("disk");
        assert!(!is_core_error(&io));
    }
}
