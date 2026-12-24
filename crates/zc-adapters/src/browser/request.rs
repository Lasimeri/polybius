//! Port of `apps/zcode-cli/packages/adapters/src/browser/request.ts` (55 lines): what one request
//! to the managed browser needs besides the browser: its cancellation, whether it can have had an
//! effect, and the code of its error.
//!
//! What differs: a JavaScript `Error` is a [`BrowserError`], its `name` and its `message`; a thrown
//! value that is no `Error` cannot occur. The promise of a race is a [`Deferred`] that the thread
//! of the work resolves.

use std::fmt;
use std::sync::OnceLock;

use zc_contracts::interfaces::browser_control_port::{
    BrowserCommand, BrowserErrorCode, BrowserPlaywrightAction, BrowserPlaywrightLocatorOperation,
};
use zc_regex::JsRegex;
use zc_rt::latch::Deferred;
use zc_rt::{CancelToken, RtError};

/// An `Error` of the original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserError {
    /// `error.name`.
    pub name: String,
    /// `error.message`.
    pub message: String,
}

impl BrowserError {
    /// `new Error(message)`.
    pub fn new(message: impl Into<String>) -> BrowserError {
        BrowserError {
            name: "Error".to_string(),
            message: message.into(),
        }
    }
}

impl fmt::Display for BrowserError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BrowserError {}

/// The error of a cancelled command.
pub fn abort_error() -> BrowserError {
    BrowserError {
        name: "AbortError".to_string(),
        message: "Browser command cancelled".to_string(),
    }
}

/// The outcome of `promise`, or [`abort_error`] when `signal` fires first or has fired already.
/// A promise whose thread ended without an answer (the original has no such case) is an error,
/// unless `signal` has fired. An answer that comes right behind the signal, before this thread
/// has woken, is still taken; in the original the signal wins.
pub fn race_with_abort<T: Send + 'static>(
    promise: Deferred<Result<T, BrowserError>>,
    signal: &CancelToken,
) -> Result<T, BrowserError> {
    if signal.is_cancelled() {
        return Err(abort_error());
    }
    match promise.wait(signal) {
        Ok(outcome) => outcome,
        Err(RtError::Cancelled(_)) => Err(abort_error()),
        Err(_) if signal.is_cancelled() => Err(abort_error()),
        Err(other) => Err(BrowserError::new(other.to_string())),
    }
}

/// Whether a command that was cut off may have changed the page or the browser.
pub fn has_side_effects(command: &BrowserCommand) -> bool {
    use BrowserPlaywrightLocatorOperation as Operation;
    match command {
        BrowserCommand::Playwright {
            action: BrowserPlaywrightAction::Locator { operation, .. },
            ..
        } => matches!(
            operation,
            Operation::Click
                | Operation::Dblclick
                | Operation::Fill
                | Operation::Press
                | Operation::SelectOption
                | Operation::SetChecked
        ),
        BrowserCommand::Playwright { action, .. } => {
            matches!(action, BrowserPlaywrightAction::Evaluate { .. })
        }
        _ => matches!(
            command,
            BrowserCommand::Navigate { .. }
                | BrowserCommand::Back { .. }
                | BrowserCommand::Forward { .. }
                | BrowserCommand::Reload { .. }
                | BrowserCommand::Click { .. }
                | BrowserCommand::Fill { .. }
                | BrowserCommand::Type { .. }
                | BrowserCommand::Press { .. }
                | BrowserCommand::CuaKeypress { .. }
                | BrowserCommand::Scroll { .. }
                | BrowserCommand::CuaScroll { .. }
                | BrowserCommand::DomCuaScroll { .. }
                | BrowserCommand::Hover { .. }
                | BrowserCommand::Select { .. }
                | BrowserCommand::Check { .. }
                | BrowserCommand::Drag { .. }
                | BrowserCommand::CuaDrag { .. }
                | BrowserCommand::HandleDialog { .. }
                | BrowserCommand::Close { .. }
                | BrowserCommand::NewTab
                | BrowserCommand::Evaluate { .. }
        ),
    }
}

/// The code under which an error is reported.
pub fn classify_error(error: &BrowserError) -> BrowserErrorCode {
    static GONE: OnceLock<JsRegex> = OnceLock::new();
    match error.name.as_str() {
        "AbortError" => return BrowserErrorCode::Cancelled,
        "TimeoutError" => return BrowserErrorCode::Timeout,
        _ => {}
    }
    let gone = GONE.get_or_init(|| {
        JsRegex::new("unavailable|closed|disconnected", "iu")
            .expect("the pattern is a valid expression")
    });
    if gone.is_match(&error.message) {
        return BrowserErrorCode::BackendUnavailable;
    }
    BrowserErrorCode::ExecutionError
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::thread;
    use std::time::Duration;
    use zc_rt::CancelReason;
    use zc_rt::latch::deferred;

    /// The rows of one kind of lanes/t18/browser_request_probe.out.
    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t18/browser_request_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn error_of(value: &Value) -> BrowserError {
        BrowserError {
            name: value["name"].as_str().unwrap().to_string(),
            message: value["message"].as_str().unwrap().to_string(),
        }
    }

    #[test]
    fn commands_with_side_effects_are_the_originals() {
        let rows = rows("sideEffects");
        let wrong: Vec<String> = rows
            .iter()
            .filter(|row| {
                let command: BrowserCommand =
                    serde_json::from_value(row["command"].clone()).unwrap();
                json!(has_side_effects(&command)) != row["value"]
            })
            .map(|row| row["command"].to_string())
            .collect();
        let first = wrong.iter().take(5).cloned().collect::<Vec<_>>().join("\n");
        assert_eq!((rows.len(), wrong.len()), (73, 0), "{first}");
    }

    #[test]
    fn errors_have_the_codes_of_the_original() {
        let rows = rows("classify");
        assert_eq!(rows.len(), 13);
        for row in rows {
            assert_eq!(
                json!(classify_error(&error_of(&row))),
                row["value"],
                "{row}"
            );
        }
    }

    #[test]
    fn the_error_of_a_cancelled_command_is_the_originals() {
        let row = &rows("abortError")[0];
        assert_eq!(abort_error(), error_of(&row["error"]));
        assert_eq!(json!(classify_error(&abort_error())), row["value"]);
    }

    /// The ten recorded orders of an abort and an answer; the steps after the start of the race run
    /// on a second thread.
    #[test]
    fn a_race_ends_as_the_originals() {
        let rows = rows("race");
        assert_eq!(rows.len(), 10);
        for row in rows {
            let signal = CancelToken::new();
            let (resolver, promise) = deferred::<Result<String, BrowserError>>();
            let steps =
                |name: &str| -> Vec<String> { serde_json::from_value(row[name].clone()).unwrap() };
            let (before, after) = (steps("before"), steps("after"));
            let token = signal.clone();
            let run = move |step: &str| match step {
                "abort" => {
                    token.cancel(CancelReason::User);
                }
                "resolve" => resolver.resolve(Ok("value".to_string())),
                "reject" => resolver.resolve(Err(BrowserError {
                    name: "TimeoutError".to_string(),
                    message: "late".to_string(),
                })),
                other => panic!("{other}"),
            };
            for step in &before {
                run(step);
            }
            // The first step comes after the race has begun to wait, the next one after it has ended.
            let (ended, race_ended) = deferred::<()>();
            let late = thread::spawn(move || {
                thread::sleep(Duration::from_millis(5));
                for (at, step) in after.iter().enumerate() {
                    if at == 1 {
                        race_ended
                            .wait_timeout(Duration::from_secs(20), &CancelToken::new())
                            .unwrap();
                    }
                    run(step);
                }
            });
            let outcome = match race_with_abort(promise, &signal) {
                Ok(value) => json!({ "value": value }),
                Err(error) => json!({"error": {"name": error.name, "message": error.message}}),
            };
            ended.resolve(());
            late.join().unwrap();
            assert_eq!(outcome, row["outcome"], "{row}");
        }
    }
}
