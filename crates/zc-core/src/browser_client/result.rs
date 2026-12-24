//! Port of `apps/zcode-cli/packages/core/src/browser-client/result.ts` (54 lines): what the
//! browser client makes of the result of one command.
//!
//! What differs: what the client throws is a [`BrowserClientError`]: the original's class
//! [`BrowserCommandError`], or a plain `Error` with its name, its message and its cause. The command
//! in an error is its JSON: the client's commands carry the values of the model unchecked, and the
//! typed `BrowserCommand` cannot hold those.

use std::fmt;

use serde::Serialize;
use serde_json::{Value, json};
use zc_contracts::interfaces::browser_control_port as port;
use zc_contracts::interfaces::browser_control_port::{BrowserCommandResult, BrowserErrorCode};

/// The error of a browser command that failed.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowserCommandError {
    /// `error.message`.
    pub message: String,
    /// The code of the result, or the caller's fallback code.
    pub code: String,
    /// The command as JSON.
    pub command: Value,
    pub result: BrowserCommandResult,
}

impl BrowserCommandError {
    /// `error.name`.
    pub const NAME: &'static str = "BrowserCommandError";

    /// `new BrowserCommandError(command, result, fallbackCode)`.
    pub fn new(
        command: &impl Serialize,
        result: BrowserCommandResult,
        fallback_code: &str,
    ) -> BrowserCommandError {
        let known = result.error.as_ref().map(|error| json!(error.code));
        let code = known
            .as_ref()
            .and_then(Value::as_str)
            .unwrap_or(fallback_code)
            .to_string();
        let message = result.error.as_ref().map_or_else(
            || format!("Browser command failed: {code}"),
            |error| error.message.clone(),
        );
        BrowserCommandError {
            message,
            code,
            command: json!(command),
            result,
        }
    }
}

impl fmt::Display for BrowserCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BrowserCommandError {}

/// What the browser client throws.
#[derive(Debug, Clone, PartialEq)]
pub enum BrowserClientError {
    /// A [`BrowserCommandError`].
    Command(Box<BrowserCommandError>),
    /// Any other `Error`: its name and its message.
    Error { name: String, message: String },
    /// `new Error(message, { cause })`.
    Caused {
        message: String,
        cause: Box<BrowserClientError>,
    },
}

impl BrowserClientError {
    /// `new Error(message)`.
    pub fn new(message: impl Into<String>) -> BrowserClientError {
        BrowserClientError::Error {
            name: "Error".to_string(),
            message: message.into(),
        }
    }

    /// `new TypeError(message)`.
    pub fn type_error(message: impl Into<String>) -> BrowserClientError {
        BrowserClientError::Error {
            name: "TypeError".to_string(),
            message: message.into(),
        }
    }

    /// `error.name`.
    pub fn name(&self) -> &str {
        match self {
            BrowserClientError::Command(_) => BrowserCommandError::NAME,
            BrowserClientError::Error { name, .. } => name,
            BrowserClientError::Caused { .. } => "Error",
        }
    }

    /// `error.message`.
    pub fn message(&self) -> &str {
        match self {
            BrowserClientError::Command(error) => &error.message,
            BrowserClientError::Error { message, .. } => message,
            BrowserClientError::Caused { message, .. } => message,
        }
    }

    /// `error.cause`.
    pub fn cause(&self) -> Option<&BrowserClientError> {
        match self {
            BrowserClientError::Caused { cause, .. } => Some(cause),
            _ => None,
        }
    }
}

impl fmt::Display for BrowserClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for BrowserClientError {}

impl From<BrowserCommandError> for BrowserClientError {
    fn from(error: BrowserCommandError) -> BrowserClientError {
        BrowserClientError::Command(Box::new(error))
    }
}

/// `new Uint8Array(Buffer.from(base64, "base64"))`.
pub fn base64_to_bytes(base64: &str) -> Vec<u8> {
    zc_libs::codec::base64_decode_lenient(base64)
}

/// The result, or its error when the command failed.
pub fn expect_ok(
    command: &impl Serialize,
    result: BrowserCommandResult,
) -> Result<BrowserCommandResult, BrowserClientError> {
    if !result.ok {
        let error = BrowserCommandError::new(command, result, "browser_command_failed");
        return Err(error.into());
    }
    Ok(result)
}

/// The payload of a result; a result that is ok and has none is an `execution_error`.
pub fn expect_payload<T>(
    command: &impl Serialize,
    result: &BrowserCommandResult,
    value: Option<T>,
    payload_name: &str,
) -> Result<T, BrowserClientError> {
    if !result.ok {
        expect_ok(command, result.clone())?;
    }
    value.ok_or_else(|| {
        let failed = BrowserCommandResult {
            ok: false,
            error: Some(port::BrowserCommandError {
                code: BrowserErrorCode::ExecutionError,
                message: format!("Browser result missing {payload_name}"),
                side_effect: None,
            }),
            ..result.clone()
        };
        BrowserCommandError::new(command, failed, "execution_error").into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_contracts::interfaces::browser_control_port::BrowserCommand;

    /// The rows of one kind of lanes/t18/browser_selection_probe.out.
    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t18/browser_selection_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn command_and_result(row: &Value) -> (BrowserCommand, BrowserCommandResult) {
        (
            serde_json::from_value(row["command"].clone()).unwrap(),
            serde_json::from_value(row["result"].clone()).unwrap(),
        )
    }

    fn assert_outcome<T: Into<Value>>(row: &Value, outcome: Result<T, BrowserClientError>) {
        match outcome {
            Ok(value) => assert_eq!(Some(&value.into()), row.get("value"), "{row}"),
            Err(error) => {
                let shown = match &error {
                    BrowserClientError::Command(inner) => json!({
                        "name": error.name(),
                        "message": error.message(),
                        "code": inner.code,
                        "command": inner.command,
                        "result": inner.result,
                    }),
                    _ => json!({ "name": error.name(), "message": error.message() }),
                };
                assert_eq!(Some(&shown), row.get("error"), "{row}");
            }
        }
    }

    #[test]
    fn base64_is_read_as_a_buffer_reads_it() {
        let rows = rows("base64");
        assert_eq!(rows.len(), 15);
        for row in rows {
            let bytes = base64_to_bytes(row["text"].as_str().unwrap());
            assert_eq!(json!(bytes), row["bytes"], "{row}");
        }
    }

    #[test]
    fn a_failed_command_is_the_originals_error() {
        let rows = rows("expectOk");
        assert_eq!(rows.len(), 6);
        for row in rows {
            let (command, result) = command_and_result(&row);
            let outcome = expect_ok(&command, result).map(|result| json!(result));
            assert_outcome(&row, outcome);
        }
    }

    #[test]
    fn a_missing_payload_is_the_originals_error() {
        let rows = rows("expectPayload");
        assert_eq!(rows.len(), 24);
        for row in rows {
            let (command, result) = command_and_result(&row);
            let payload = Some(row["payload"].clone()).filter(|value| value != "UNDEFINED");
            let name = row["name"].as_str().unwrap();
            assert_outcome(&row, expect_payload(&command, &result, payload, name));
        }
    }
}
