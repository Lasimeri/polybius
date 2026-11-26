//! Port of `packages/shared/src/process-diagnostic.ts`: the one-line stderr contract of process
//! diagnostics.
//!
//! Early in startup or on a protocol fault stdout is not usable yet, so process diagnostics use
//! a separate single-line stderr contract.

use serde::{Deserialize, Serialize};
use zc_schema::Schema;
use zc_schema::schema::{enum_, literal, number, object, string, uuid};

/// The prefix of a diagnostic line.
pub const ZCODE_PROCESS_DIAGNOSTIC_PREFIX: &str = "[zcode-process-exception] ";
/// The longest error name, in characters.
pub const ZCODE_PROCESS_DIAGNOSTIC_NAME_MAX_CHARS: usize = 128;
/// The longest message, in characters.
pub const ZCODE_PROCESS_DIAGNOSTIC_MESSAGE_MAX_CHARS: usize = 4_000;
/// The longest stack, in characters.
pub const ZCODE_PROCESS_DIAGNOSTIC_STACK_MAX_CHARS: usize = 16_000;
/// The longest diagnostic line, in characters (UTF-16 units).
pub const ZCODE_PROCESS_DIAGNOSTIC_MAX_LINE_CHARS: usize = 128 * 1024;
/// The marker of a log line that says the agent lifecycle was already reported.
pub const ZCODE_AGENT_LIFECYCLE_LOG_MARKER: &str = "[zcode-agent-lifecycle-reported]";

fn process_error_kind_schema() -> Schema {
    enum_(&["uncaughtException", "unhandledRejection"])
}

/// The schema of [`ZCodeProcessDiagnostic`].
pub fn zcode_process_diagnostic_schema() -> Schema {
    object([
        ("version", literal(1)),
        ("errorId", uuid()),
        ("kind", process_error_kind_schema()),
        ("origin", process_error_kind_schema()),
        (
            "name",
            string().min(1).max(ZCODE_PROCESS_DIAGNOSTIC_NAME_MAX_CHARS),
        ),
        (
            "message",
            string().max(ZCODE_PROCESS_DIAGNOSTIC_MESSAGE_MAX_CHARS),
        ),
        (
            "stack",
            string()
                .max(ZCODE_PROCESS_DIAGNOSTIC_STACK_MAX_CHARS)
                .optional(),
        ),
        ("occurredAt", number().int().nonnegative()),
    ])
    .strict()
}

/// The process event that produced a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProcessErrorKind {
    /// `"uncaughtException"`
    UncaughtException,
    /// `"unhandledRejection"`
    UnhandledRejection,
}

/// The type of [`zcode_process_diagnostic_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ZCodeProcessDiagnostic {
    /// The contract version, always `1` (the schema rejects any other).
    pub version: u64,
    /// A UUID that identifies the error.
    pub error_id: String,
    /// The event kind.
    pub kind: ProcessErrorKind,
    /// The event origin.
    pub origin: ProcessErrorKind,
    /// The error name.
    pub name: String,
    /// The error message.
    pub message: String,
    /// The stack trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    /// When the error happened, epoch milliseconds.
    pub occurred_at: i64,
}

/// Reads a diagnostic from one stderr line; `None` for ordinary output and broken frames.
pub fn parse_zcode_process_diagnostic(line: &str) -> Option<ZCodeProcessDiagnostic> {
    if !line.starts_with(ZCODE_PROCESS_DIAGNOSTIC_PREFIX)
        || zc_json::utf16::len(line) > ZCODE_PROCESS_DIAGNOSTIC_MAX_LINE_CHARS
    {
        return None;
    }
    // The diagnostic side channel must not break the business protocol or the exit handling
    // because of a damaged frame.
    let value: serde_json::Value =
        serde_json::from_str(&line[ZCODE_PROCESS_DIAGNOSTIC_PREFIX.len()..]).ok()?;
    let parsed = zcode_process_diagnostic_schema().safe_parse(&value);
    if !parsed.success {
        return None;
    }
    zc_schema::typed::from_value(parsed.data?).ok()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn diagnostic() -> Value {
        json!({
            "version": 1,
            "errorId": "1f51b7dc-c52a-46ad-bc97-d2f984e6e3de",
            "kind": "uncaughtException",
            "origin": "uncaughtException",
            "name": "TypeError",
            "message": "test exception",
            "stack": "TypeError: test exception\n    at run (C:\\repo\\cli.js:1:2)",
            "occurredAt": 123
        })
    }

    fn line(value: &Value) -> String {
        format!(
            "{ZCODE_PROCESS_DIAGNOSTIC_PREFIX}{}",
            zc_json::stringify::to_string(value)
        )
    }

    // From test/process-diagnostic.test.ts (the host IPC half belongs to zcode_protocol).
    #[test]
    fn preserves_a_multiline_stack_in_one_frame() {
        let parsed = parse_zcode_process_diagnostic(&line(&diagnostic())).expect("parsed");
        assert_eq!(
            serde_json::to_value(&parsed).expect("serializes"),
            diagnostic()
        );
    }

    #[test]
    fn rejects_bad_versions_extra_fields_and_ordinary_logs() {
        let overrides = [
            ("version", json!(2)),
            ("taskId", json!("private")),
            ("kind", json!("console.error")),
            ("message", json!("x".repeat(4001))),
        ];
        for (key, field) in overrides {
            let mut value = diagnostic();
            value[key] = field;
            assert_eq!(parse_zcode_process_diagnostic(&line(&value)), None);
        }
        let lines = [
            "Error: ordinary stderr".to_owned(),
            format!("{ZCODE_PROCESS_DIAGNOSTIC_PREFIX}{{"),
            format!(
                "{ZCODE_PROCESS_DIAGNOSTIC_PREFIX}{}",
                "x".repeat(ZCODE_PROCESS_DIAGNOSTIC_MAX_LINE_CHARS)
            ),
        ];
        for text in lines {
            assert_eq!(parse_zcode_process_diagnostic(&text), None);
        }
    }
}
