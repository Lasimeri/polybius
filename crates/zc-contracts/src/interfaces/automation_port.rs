//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/automation.port.ts`: the scheduled
//! task management boundary.
//!
//! Differences from the TypeScript:
//! - `AutomationCreateLimitError` reaches callers through the port's `PortError` as a failure
//!   named `AutomationCreateLimitError` (`From` below); [`is_automation_create_limit_error`]
//!   recognises the error itself, such a `PortError`, and any error whose message contains the
//!   code (the TypeScript duck-typing on `code` and `message`).
//! - `cause?: unknown` is an optional shared `dyn Error`.

use std::error::Error;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::session_port::PortError;
use crate::tools::automation::{CronAutomation, CronCreateInput, CronDeleteInput, CronUpdateInput};

pub const AUTOMATION_CREATE_LIMIT_ERROR_CODE: &str = "AUTOMATION_CREATE_LIMIT_REACHED";

/// `class AutomationCreateLimitError extends Error` (`code` is
/// [`AUTOMATION_CREATE_LIMIT_ERROR_CODE`]).
#[derive(Debug, Clone)]
pub struct AutomationCreateLimitError {
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
}

impl AutomationCreateLimitError {
    /// The error class name.
    pub const NAME: &'static str = "AutomationCreateLimitError";
    /// `code`.
    pub const CODE: &'static str = AUTOMATION_CREATE_LIMIT_ERROR_CODE;

    pub fn new(
        message: impl Into<String>,
        cause: Option<Arc<dyn Error + Send + Sync>>,
    ) -> AutomationCreateLimitError {
        AutomationCreateLimitError {
            message: message.into(),
            cause,
        }
    }
}

impl fmt::Display for AutomationCreateLimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for AutomationCreateLimitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| cause as &(dyn Error + 'static))
    }
}

impl From<AutomationCreateLimitError> for PortError {
    fn from(error: AutomationCreateLimitError) -> Self {
        PortError::named(AutomationCreateLimitError::NAME, error.message)
    }
}

/// `isAutomationCreateLimitError(error)`.
pub fn is_automation_create_limit_error(error: &(dyn Error + 'static)) -> bool {
    if error.downcast_ref::<AutomationCreateLimitError>().is_some() {
        return true;
    }
    if let Some(PortError::Failed { name, .. }) = error.downcast_ref::<PortError>()
        && name == AutomationCreateLimitError::NAME
    {
        return true;
    }
    error
        .to_string()
        .contains(AUTOMATION_CREATE_LIMIT_ERROR_CODE)
}

/// What the executor knows about the call that creates an automation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationCreateContext {
    /// The model of the runtime the current tool call runs in; injected by the executor, not
    /// taken from the model input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The session of the current tool call; later fires of a session cron reuse it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// The scheduled task management boundary.
pub trait AutomationPort: Send + Sync {
    fn create(
        &self,
        input: &CronCreateInput,
        context: Option<&AutomationCreateContext>,
    ) -> Result<CronAutomation, PortError>;
    fn update(&self, input: &CronUpdateInput) -> Result<CronAutomation, PortError>;
    fn list(&self) -> Result<Vec<CronAutomation>, PortError>;
    fn delete(&self, input: &CronDeleteInput) -> Result<bool, PortError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_limit_errors_are_recognised_in_every_form() {
        let error = AutomationCreateLimitError::new("too many", None);
        assert!(is_automation_create_limit_error(&error));
        let port_error: PortError = error.into();
        assert!(is_automation_create_limit_error(&port_error));
        let by_message = std::io::Error::other("host said AUTOMATION_CREATE_LIMIT_REACHED");
        assert!(is_automation_create_limit_error(&by_message));
        assert!(!is_automation_create_limit_error(&std::io::Error::other(
            "other"
        )));
    }
}
