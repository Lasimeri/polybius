//! Port of `apps/zcode-cli/packages/contracts/src/logging/logger.ts`: the logger contracts, a
//! cross-cutting logging capability.
//!
//! Differences from the TypeScript:
//! - `LogLevel` (an `as const` object of numbers plus the union of its values) is an enum that
//!   crosses JSON as the number; `LogLevelName` is [`LOG_LEVEL_NAME`] plus [`LogLevel::name`].
//! - `timestamp: Date` is epoch milliseconds, an ISO string in JSON (the convention of lane o4).
//! - The inline union of `status` is the enum [`LogStatus`].
//! - `Logger.error(message, error?, context?)` takes the error as `&dyn std::error::Error`.

use std::error::Error;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::interfaces::shared::TraceId;

// -----------------------------------------------
// Log Levels
// -----------------------------------------------

/// The log levels, ordered by severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    /// `0`
    Debug,
    /// `1`
    Info,
    /// `2`
    Warn,
    /// `3`
    Error,
}

impl LogLevel {
    /// The number of the level.
    pub fn as_i64(self) -> i64 {
        match self {
            LogLevel::Debug => 0,
            LogLevel::Info => 1,
            LogLevel::Warn => 2,
            LogLevel::Error => 3,
        }
    }

    /// The level of a number, `None` for any other number.
    pub fn from_i64(value: i64) -> Option<Self> {
        match value {
            0 => Some(LogLevel::Debug),
            1 => Some(LogLevel::Info),
            2 => Some(LogLevel::Warn),
            3 => Some(LogLevel::Error),
            _ => None,
        }
    }

    /// `LogLevelName[level]`.
    pub fn name(self) -> &'static str {
        match self {
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }
}

impl Serialize for LogLevel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.as_i64())
    }
}

impl<'de> Deserialize<'de> for LogLevel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = i64::deserialize(deserializer)?;
        LogLevel::from_i64(value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid log level {value}")))
    }
}

/// `LogLevelName`: each level with its name.
pub const LOG_LEVEL_NAME: [(LogLevel, &str); 4] = [
    (LogLevel::Debug, "DEBUG"),
    (LogLevel::Info, "INFO"),
    (LogLevel::Warn, "WARN"),
    (LogLevel::Error, "ERROR"),
];

/// `"started" | "waiting" | "completed" | "failed" | "cancelled"`: the `status` of a log entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LogStatus {
    /// `"started"`
    #[serde(rename = "started")]
    Started,
    /// `"waiting"`
    #[serde(rename = "waiting")]
    Waiting,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
}

// -----------------------------------------------
// Log Entry
// -----------------------------------------------

/// One log record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub timestamp: i64,
    pub level: LogLevel,
    pub level_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<TraceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<LogStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<LogError>,
}

/// An error as it is logged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogError {
    pub name: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Box<LogError>>,
}

// -----------------------------------------------
// Log Context
// -----------------------------------------------

/// The context a log call or a child logger carries; any other key is kept in `extra`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<TraceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<LogStatus>,
    /// `[key: string]: unknown`.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// -----------------------------------------------
// Logger Port Interface
// -----------------------------------------------

/// The logger boundary.
pub trait Logger: Send + Sync {
    fn debug(&self, message: &str, context: Option<&LogContext>);
    fn info(&self, message: &str, context: Option<&LogContext>);
    fn warn(&self, message: &str, context: Option<&LogContext>);
    fn error(
        &self,
        message: &str,
        error: Option<&(dyn Error + 'static)>,
        context: Option<&LogContext>,
    );
    /// A logger that adds `context` to every record.
    fn child(&self, context: &LogContext) -> Arc<dyn Logger>;
}

// -----------------------------------------------
// Logger Factory
// -----------------------------------------------

/// Creates loggers.
pub trait LoggerFactory: Send + Sync {
    fn create_logger(&self, category: &str) -> Arc<dyn Logger>;
    fn with_context(&self, context: &LogContext) -> Arc<dyn Logger>;
    fn set_level(&self, level: LogLevel);
    /// The member `scheduleLogRetentionCleanup` that a factory of the original may have beside
    /// this interface: the function when this factory has it, `None` when it has not. The function
    /// takes the `logger` of its options.
    #[allow(clippy::type_complexity)]
    fn schedule_log_retention_cleanup(&self) -> Option<Box<dyn Fn(Option<Arc<dyn Logger>>) + '_>> {
        None
    }
}

/// Removes secrets from values before they are logged.
pub trait LogRedactor: Send + Sync {
    fn redact(&self, value: &Value) -> Value;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn levels_are_numbers_with_names() {
        for (level, name) in LOG_LEVEL_NAME {
            assert_eq!(level.name(), name);
            let number = serde_json::to_value(level).expect("serializes");
            assert_eq!(number, json!(level.as_i64()));
            assert_eq!(
                serde_json::from_value::<LogLevel>(number).expect("reads"),
                level
            );
        }
        assert!(LogLevel::Debug < LogLevel::Error);
        assert!(serde_json::from_value::<LogLevel>(json!(4)).is_err());
    }

    #[test]
    fn the_context_keeps_unknown_keys() {
        let value = json!({ "traceId": "t", "status": "waiting", "attempt": 2 });
        let context: LogContext = serde_json::from_value(value.clone()).expect("reads");
        assert_eq!(context.status, Some(LogStatus::Waiting));
        assert_eq!(context.extra.get("attempt"), Some(&json!(2)));
        assert_eq!(serde_json::to_value(&context).expect("writes"), value);
    }
}
