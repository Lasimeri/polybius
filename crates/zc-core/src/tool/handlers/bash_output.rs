//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-output.ts`: the Bash tool output
//! made from an execution result, with its execution telemetry.
//!
//! Differences from the TypeScript:
//! - `toBashOutput` takes the tool execution context only for the image processor port, which
//!   the context does not have yet (see `bash_image_output`); here it takes no context.
//! - The GitHub rate-limit hint reads the wall clock; `now_ms` is passed in
//!   ([`BashOutputOptions::now_ms`]).
//! - `ExecutionStatus` maps one to one onto `BashOutputStatus` and `ToolCommandStatus`.

use serde_json::{Map, Value};
use zc_contracts::interfaces::execution_port::{ExecutionResult, ExecutionStatus};
use zc_contracts::tools::bash::{BashInput, BashOutput, BashOutputStatus};
use zc_contracts::tools::performance::{
    CommandExecutionTelemetry, ToolCommandStatus, ToolExecutionTelemetry,
    ToolExecutionTelemetryDetail,
};

use super::bash_cwd_policy::append_bash_cwd_stderr_suffix;
use super::bash_gh_rate_limit::get_gh_rate_limit_hint;
use super::bash_image_output::{BashImageSource, prepare_bash_image_output};
use super::bash_semantics::{
    BashReturnCodeFacts, interpret_bash_return_code, is_bash_provider_error_status,
    is_silent_bash_command, strip_claude_code_hint_lines,
};
use super::tool_perf::{
    attach_tool_execution_telemetry, classify_command, classify_safe_command_identity,
    command_hash, compact_tool_execution_telemetry, round_non_negative_ms,
};

/// When the first output of a command arrived, seen from its progress events.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BashProgressTiming {
    /// Milliseconds from the start to the first progress event with output.
    pub first_output_ms: Option<i64>,
}

/// The extra inputs of [`to_bash_output`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BashOutputOptions {
    /// What the progress events saw.
    pub progress_timing: Option<BashProgressTiming>,
    /// A line for stderr (the working-directory reset notice).
    pub stderr_suffix: Option<String>,
    /// The wall clock in milliseconds (for the GitHub rate-limit hint's cooldown).
    pub now_ms: u64,
}

/// The Bash output of a finished execution.
pub fn to_bash_output(
    result: &ExecutionResult,
    input: &BashInput,
    options: &BashOutputOptions,
) -> BashOutput {
    let stdout_persisted_output_path = result.stdout.artifact_path.clone();
    let stderr_persisted_output_path = result.stderr.artifact_path.clone();
    let persisted_output_path = stdout_persisted_output_path
        .clone()
        .or_else(|| stderr_persisted_output_path.clone());
    let stdout_persisted_output_size = result.stdout.artifact_bytes;
    let stderr_persisted_output_size = result.stderr.artifact_bytes;
    // artifactBytes is the size of the file after its cap, not the size the model is told:
    // the persisted-output text uses the stream bytes observed before truncation.
    let persisted_output_size = persisted_output_path.as_ref().map(|_| {
        (if stdout_persisted_output_path.is_some() {
            result.stdout.bytes
        } else {
            0
        }) + (if stderr_persisted_output_path.is_some() {
            result.stderr.bytes
        } else {
            0
        })
    });
    let stderr_text = if !result.stderr.text.is_empty() {
        result.stderr.text.as_str()
    } else {
        result
            .error
            .as_ref()
            .map_or("", |error| error.message.as_str())
    };
    let stderr = append_bash_cwd_stderr_suffix(stderr_text, options.stderr_suffix.as_deref());
    let return_code_interpretation =
        interpret_bash_return_code(&input.command, BashReturnCodeFacts::from(result));
    let provider_error = is_bash_provider_error_status(&provider_error_record(
        result,
        return_code_interpretation.as_deref(),
    ));
    let provider_stdout = if provider_error {
        result.stdout.text.clone()
    } else {
        strip_claude_code_hint_lines(&result.stdout.text)
    };
    let image_output = if provider_error {
        None
    } else {
        prepare_bash_image_output(&BashImageSource {
            artifact_path: stdout_persisted_output_path.as_deref(),
            artifact_size: stdout_persisted_output_size,
            inline: &provider_stdout,
        })
    };
    let is_image = image_output.is_some();
    let stdout = image_output.map_or(provider_stdout, |image| image.stdout);

    let gh_rate_limit_hint = if provider_error {
        None
    } else {
        get_gh_rate_limit_hint(&input.command, &result.stdout.text, options.now_ms)
    };
    let output = BashOutput {
        stdout,
        stderr,
        status: Some(bash_output_status(result.status)),
        exit_code: result.exit_code,
        signal: result.signal.clone(),
        timed_out: Some(result.timed_out),
        cancelled: Some(result.cancelled),
        stdout_truncated: Some(result.stdout.truncated),
        stderr_truncated: Some(result.stderr.truncated),
        stdout_bytes: Some(result.stdout.bytes),
        stderr_bytes: Some(result.stderr.bytes),
        raw_output_path: persisted_output_path.clone(),
        interrupted: result.timed_out || result.cancelled,
        is_image: Some(is_image),
        background_task_id: None,
        backgrounded_by_user: None,
        assistant_auto_backgrounded: None,
        dangerously_disable_sandbox: input.dangerously_disable_sandbox,
        return_code_interpretation,
        no_output_expected: Some(is_silent_bash_command(&input.command)),
        structured_content: None,
        persisted_output_path,
        stdout_persisted_output_path,
        stderr_persisted_output_path,
        persisted_output_size,
        stdout_persisted_output_size,
        stderr_persisted_output_size,
        stale_read_file_state_hint: None,
        gh_rate_limit_hint: gh_rate_limit_hint.map(str::to_string),
        perf: None,
    };
    attach_tool_execution_telemetry(
        output,
        create_bash_performance_telemetry(input, result, options.progress_timing),
    )
}

fn provider_error_record(result: &ExecutionResult, interpretation: Option<&str>) -> Value {
    let mut record = Map::new();
    if let Some(exit_code) = result.exit_code {
        record.insert("exitCode".to_string(), Value::from(exit_code));
    }
    if let Some(interpretation) = interpretation {
        record.insert(
            "returnCodeInterpretation".to_string(),
            Value::from(interpretation),
        );
    }
    record.insert(
        "status".to_string(),
        Value::from(execution_status_name(result.status)),
    );
    Value::Object(record)
}

fn execution_status_name(status: ExecutionStatus) -> &'static str {
    match status {
        ExecutionStatus::Completed => "completed",
        ExecutionStatus::Failed => "failed",
        ExecutionStatus::TimedOut => "timed_out",
        ExecutionStatus::Cancelled => "cancelled",
        ExecutionStatus::SpawnError => "spawn_error",
    }
}

fn bash_output_status(status: ExecutionStatus) -> BashOutputStatus {
    match status {
        ExecutionStatus::Completed => BashOutputStatus::Completed,
        ExecutionStatus::Failed => BashOutputStatus::Failed,
        ExecutionStatus::TimedOut => BashOutputStatus::TimedOut,
        ExecutionStatus::Cancelled => BashOutputStatus::Cancelled,
        ExecutionStatus::SpawnError => BashOutputStatus::SpawnError,
    }
}

fn create_bash_performance_telemetry(
    input: &BashInput,
    result: &ExecutionResult,
    progress_timing: Option<BashProgressTiming>,
) -> Option<ToolExecutionTelemetry> {
    let output_bytes = result.stdout.bytes + result.stderr.bytes;
    let first_output_ms = progress_timing.and_then(|timing| timing.first_output_ms);
    let run_ms = round_non_negative_ms(result.duration_ms as f64);
    let identity = classify_safe_command_identity(&input.command);
    command_telemetry(CommandExecutionTelemetry {
        run_ms: Some(run_ms),
        first_output_ms,
        no_output_ms: Some(first_output_ms.unwrap_or(run_ms)),
        exit_code: result.exit_code,
        timed_out: Some(result.timed_out),
        output_bytes: Some(output_bytes),
        category: Some(classify_command(&input.command).to_string()),
        name: Some(identity.name),
        count: identity.count,
        status: resolve_bash_command_status(result),
        hash: Some(command_hash(&input.command)),
    })
}

/// The telemetry of a command that went to the background.
pub fn create_bash_background_performance_telemetry(
    input: &BashInput,
) -> Option<ToolExecutionTelemetry> {
    let identity = classify_safe_command_identity(&input.command);
    command_telemetry(CommandExecutionTelemetry {
        run_ms: None,
        first_output_ms: None,
        no_output_ms: None,
        exit_code: None,
        timed_out: None,
        output_bytes: None,
        category: Some(classify_command(&input.command).to_string()),
        name: Some(identity.name),
        count: identity.count,
        status: ToolCommandStatus::Backgrounded,
        hash: Some(command_hash(&input.command)),
    })
}

/// The telemetry of a blank command.
pub fn create_empty_bash_performance_telemetry(
    input: &BashInput,
) -> Option<ToolExecutionTelemetry> {
    command_telemetry(CommandExecutionTelemetry {
        run_ms: None,
        first_output_ms: None,
        no_output_ms: None,
        exit_code: None,
        timed_out: None,
        output_bytes: None,
        category: Some("empty".to_string()),
        name: Some("empty".to_string()),
        count: Some(0),
        status: ToolCommandStatus::Completed,
        hash: Some(command_hash(&input.command)),
    })
}

fn command_telemetry(command: CommandExecutionTelemetry) -> Option<ToolExecutionTelemetry> {
    compact_tool_execution_telemetry(&ToolExecutionTelemetry {
        total_ms: None,
        permission_wait_ms: None,
        detail: Some(ToolExecutionTelemetryDetail::Command { command }),
    })
}

fn resolve_bash_command_status(result: &ExecutionResult) -> ToolCommandStatus {
    if result.timed_out {
        return ToolCommandStatus::TimedOut;
    }
    if result.cancelled {
        return ToolCommandStatus::Cancelled;
    }
    match result.status {
        ExecutionStatus::Completed if result.exit_code.is_some_and(|code| code != 0) => {
            ToolCommandStatus::Failed
        }
        ExecutionStatus::Completed => ToolCommandStatus::Completed,
        ExecutionStatus::Failed => ToolCommandStatus::Failed,
        ExecutionStatus::TimedOut => ToolCommandStatus::TimedOut,
        ExecutionStatus::Cancelled => ToolCommandStatus::Cancelled,
        ExecutionStatus::SpawnError => ToolCommandStatus::SpawnError,
    }
}

#[cfg(test)]
mod tests {
    use zc_contracts::interfaces::execution_port::{
        ExecutionFailure, ExecutionFailureType, ExecutionStreamResult,
    };

    use super::*;

    // Expected values printed by the original: ./x js lanes/coord/bash_core_probe.ts
    // (`# toBashOutput`). The serialized output below leaves out `perf` (the original's is not
    // enumerable); key order is the contract's, which is the order of `BashOutputSchema`.

    fn stream(text: &str) -> ExecutionStreamResult {
        ExecutionStreamResult {
            text: text.to_string(),
            bytes: text.len() as i64,
            truncated: false,
            artifact_path: None,
            artifact_bytes: None,
            artifact_truncated: None,
        }
    }

    fn result() -> ExecutionResult {
        ExecutionResult {
            status: ExecutionStatus::Completed,
            exit_code: Some(0),
            signal: None,
            stdout: stream("hello\n"),
            stderr: stream(""),
            duration_ms: 12,
            timed_out: false,
            cancelled: false,
            started_at: 0,
            completed_at: 12,
            pid: Some(7),
            error: None,
            resolved_cwd: None,
        }
    }

    fn input(command: &str) -> BashInput {
        BashInput {
            command: command.to_string(),
            timeout: None,
            description: None,
            run_in_background: None,
            dangerously_disable_sandbox: None,
        }
    }

    fn visible(output: &BashOutput) -> Value {
        let mut value = serde_json::to_value(output).unwrap();
        value.as_object_mut().unwrap().remove("perf");
        value
    }

    fn perf(output: &BashOutput) -> String {
        serde_json::to_string(output.perf.as_ref().unwrap()).unwrap()
    }

    #[test]
    fn a_plain_success() {
        let output = to_bash_output(
            &result(),
            &input("echo hello"),
            &BashOutputOptions::default(),
        );
        assert_eq!(
            visible(&output),
            serde_json::json!({"stdout":"hello\n","stderr":"","status":"completed","exitCode":0,
                "timedOut":false,"cancelled":false,"stdoutTruncated":false,"stderrTruncated":false,
                "stdoutBytes":6,"stderrBytes":0,"interrupted":false,"isImage":false,
                "noOutputExpected":false})
        );
        // The original names the command "echo" (in the public command registry; its
        // classifySafeCommandIdentity("echo hello") is {"count":1,"name":"echo"}).
        assert_eq!(
            perf(&output),
            r#"{"detail":{"kind":"command","command":{"runMs":12,"noOutputMs":12,"exitCode":0,"timedOut":false,"outputBytes":6,"category":"other","name":"echo","count":1,"status":"completed","hash":"5924c5a73954bba4"}}}"#
        );
    }

    #[test]
    fn a_failure_a_timeout_a_cancel_and_a_spawn_error() {
        let failed = ExecutionResult {
            status: ExecutionStatus::Failed,
            exit_code: Some(2),
            stdout: stream("out\n"),
            stderr: stream("boom\n"),
            ..result()
        };
        let output = to_bash_output(&failed, &input("make"), &BashOutputOptions::default());
        assert_eq!(output.stderr, "boom\n");
        assert_eq!(
            output.return_code_interpretation.as_deref(),
            Some("Command exited with code 2")
        );
        assert!(perf(&output).contains(r#""status":"failed","hash":"748eb6403a1ed4c2""#));

        let timed_out = ExecutionResult {
            status: ExecutionStatus::TimedOut,
            exit_code: None,
            timed_out: true,
            signal: Some("SIGTERM".to_string()),
            stdout: stream("part"),
            error: Some(ExecutionFailure {
                type_: ExecutionFailureType::Timeout,
                message: "Command timed out after 5ms".to_string(),
                cause: None,
            }),
            ..result()
        };
        let output = to_bash_output(&timed_out, &input("sleep 9"), &BashOutputOptions::default());
        assert_eq!(output.stdout, "part");
        assert_eq!(output.stderr, "Command timed out after 5ms");
        assert!(output.interrupted);
        assert_eq!(output.signal.as_deref(), Some("SIGTERM"));
        assert_eq!(
            output.return_code_interpretation.as_deref(),
            Some("Command timed out")
        );
        assert_eq!(
            perf(&output),
            r#"{"detail":{"kind":"command","command":{"runMs":12,"noOutputMs":12,"timedOut":true,"outputBytes":4,"category":"other","name":"other","count":1,"status":"timed_out","hash":"84f6b8dbad952359"}}}"#
        );

        let cancelled = ExecutionResult {
            status: ExecutionStatus::Cancelled,
            exit_code: None,
            cancelled: true,
            stdout: stream(""),
            ..result()
        };
        let output = to_bash_output(&cancelled, &input("sleep 9"), &BashOutputOptions::default());
        assert!(output.interrupted);
        assert_eq!(
            output.return_code_interpretation.as_deref(),
            Some("Command was cancelled")
        );

        let spawn_error = ExecutionResult {
            status: ExecutionStatus::SpawnError,
            exit_code: None,
            stdout: stream(""),
            error: Some(ExecutionFailure {
                type_: ExecutionFailureType::SpawnError,
                message: "spawn bash ENOENT".to_string(),
                cause: None,
            }),
            ..result()
        };
        let output = to_bash_output(&spawn_error, &input("x"), &BashOutputOptions::default());
        assert_eq!(output.stderr, "spawn bash ENOENT");
        assert!(!output.interrupted);
        assert!(perf(&output).contains(r#""status":"spawn_error","hash":"e37c5eab78c34f0f""#));
    }

    #[test]
    fn a_persisted_output_the_cwd_suffix_and_hint_lines() {
        let persisted = ExecutionResult {
            stdout: ExecutionStreamResult {
                text: "x".repeat(40),
                bytes: 90_000,
                truncated: true,
                artifact_path: Some("/a/out.txt".to_string()),
                artifact_bytes: Some(50_000),
                artifact_truncated: None,
            },
            ..result()
        };
        let output = to_bash_output(&persisted, &input("big"), &BashOutputOptions::default());
        assert_eq!(output.raw_output_path.as_deref(), Some("/a/out.txt"));
        assert_eq!(output.persisted_output_path.as_deref(), Some("/a/out.txt"));
        assert_eq!(
            output.stdout_persisted_output_path.as_deref(),
            Some("/a/out.txt")
        );
        assert_eq!(output.persisted_output_size, Some(90_000));
        assert_eq!(output.stdout_persisted_output_size, Some(50_000));
        assert_eq!(output.stdout_truncated, Some(true));

        let suffix = ExecutionResult {
            stderr: stream("warn\n"),
            ..result()
        };
        let mut cd = input("cd /");
        cd.dangerously_disable_sandbox = Some(true);
        let options = BashOutputOptions {
            progress_timing: Some(BashProgressTiming {
                first_output_ms: Some(3),
            }),
            stderr_suffix: Some("Shell cwd was reset to /w".to_string()),
            now_ms: 0,
        };
        let output = to_bash_output(&suffix, &cd, &options);
        assert_eq!(output.stderr, "warn\nShell cwd was reset to /w");
        assert_eq!(output.dangerously_disable_sandbox, Some(true));
        assert_eq!(output.no_output_expected, Some(true));
        assert_eq!(
            perf(&output),
            r#"{"detail":{"kind":"command","command":{"runMs":12,"firstOutputMs":3,"noOutputMs":3,"exitCode":0,"timedOut":false,"outputBytes":11,"category":"other","name":"cd","count":1,"status":"completed","hash":"95a1fac76bc5ba37"}}}"#
        );

        let hints = ExecutionResult {
            stdout: stream("a\n<claude-code-hint v=\"1\" />\nb\n"),
            ..result()
        };
        let output = to_bash_output(&hints, &input("tool"), &BashOutputOptions::default());
        assert_eq!(output.stdout, "a\n\nb\n");
        assert_eq!(output.stdout_bytes, Some(31));
    }

    #[test]
    fn an_image_stdout_is_normalised_and_flagged() {
        let image = ExecutionResult {
            stdout: stream("data:image/PNG;base64,iVBORw0KGgo=\n"),
            ..result()
        };
        let output = to_bash_output(&image, &input("cat x.b64"), &BashOutputOptions::default());
        assert_eq!(output.stdout, "data:image/png;base64,iVBORw0KGgo=");
        assert_eq!(output.is_image, Some(true));
    }
}
