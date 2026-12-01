//! Port of `apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter-results.ts`: the
//! result of an execution (status, failure, the Bash result read from its file) and the events
//! that report it.
//!
//! Differences from the TypeScript: `toFailure` takes the error's message (a spawn error's
//! `cause` is not kept: an `io::Error` is no JSON value); `emit` calls the callback directly
//! (it is synchronous here).
//! The background normalisers (`ensureBackgroundOutputFiles`,
//! `normalizeBashBackgroundLifecycleForegroundResult`, `capForegroundArtifactStream`,
//! `normalizeBashBackgroundOutputLimitResult`) are at the end of the `impl`.

use zc_contracts::interfaces::execution_port::{
    ExecutionEvent, ExecutionFailure, ExecutionFailureType, ExecutionPersistOutput,
    ExecutionRequest, ExecutionResult, ExecutionRunOptions, ExecutionStatus, ExecutionStreamResult,
};

use super::bash_file_output::{BashFileOutput, diagnose_lost_bash_output};
use super::execution_adapter_types::ExitState;
use super::execution_utils::format_timeout_duration;
use super::node_execution_adapter_base::{NodeExecutionAdapterBase, persist_output_of};

impl NodeExecutionAdapterBase {
    /// `ensureBackgroundOutputFiles`: every output file exists (mode 0600, appended to).
    pub(crate) fn ensure_background_output_files(
        &self,
        paths: &super::execution_adapter_types::ExecutionOutputPaths,
    ) -> std::io::Result<()> {
        use std::os::unix::fs::OpenOptionsExt;
        let mut seen: Vec<&String> = Vec::new();
        for path in [
            &paths.output_path,
            &paths.stdout_persisted_output_path,
            &paths.stderr_persisted_output_path,
        ]
        .into_iter()
        .flatten()
        {
            if seen.contains(&path) {
                continue;
            }
            seen.push(path);
            if let Some(parent) = std::path::Path::new(path).parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .mode(0o600)
                .open(path)?;
        }
        Ok(())
    }

    /// `normalizeBashBackgroundLifecycleForegroundResult`: a lifecycle run that finished in the
    /// foreground keeps only the artifacts its original request asked for.
    pub(crate) fn normalize_bash_background_lifecycle_foreground_result(
        &self,
        mut result: ExecutionResult,
        paths: &super::execution_adapter_types::ExecutionOutputPaths,
        original_max_artifact_bytes: Option<i64>,
        original_persist_output: ExecutionPersistOutput,
    ) -> ExecutionResult {
        result.stderr = normalize_lifecycle_foreground_stream(
            std::mem::replace(&mut result.stderr, empty_stream()),
            paths.stderr_persisted_output_path.as_deref(),
            original_max_artifact_bytes,
            original_persist_output,
        );
        result.stdout = normalize_lifecycle_foreground_stream(
            std::mem::replace(&mut result.stdout, empty_stream()),
            paths.stdout_persisted_output_path.as_deref(),
            original_max_artifact_bytes,
            original_persist_output,
        );
        result
    }

    /// `normalizeBashBackgroundOutputLimitResult`.
    pub(crate) fn normalize_bash_background_output_limit_result(
        &self,
        result: ExecutionResult,
        persisted_limit_reached: bool,
    ) -> ExecutionResult {
        if !persisted_limit_reached {
            return result;
        }
        ExecutionResult {
            status: ExecutionStatus::Cancelled,
            exit_code: Some(137),
            timed_out: false,
            cancelled: true,
            error: Some(failure(
                ExecutionFailureType::OutputLimit,
                "Background command killed: output file exceeded 5GB".to_string(),
            )),
            ..result
        }
    }
}

/// `normalizeBashBackgroundLifecycleForegroundStream`.
fn normalize_lifecycle_foreground_stream(
    stream: ExecutionStreamResult,
    path: Option<&str>,
    original_max_artifact_bytes: Option<i64>,
    original_persist_output: ExecutionPersistOutput,
) -> ExecutionStreamResult {
    let should_keep_artifact = match original_persist_output {
        ExecutionPersistOutput::Always => stream.artifact_path.is_some(),
        ExecutionPersistOutput::OnTruncate => stream.truncated,
        ExecutionPersistOutput::None => false,
    };
    // A Bash command keeps its whole file; only piped executions apply an artifact budget.
    if should_keep_artifact && original_max_artifact_bytes.is_none() {
        return stream;
    }
    if should_keep_artifact
        && let Some(max_bytes) = original_max_artifact_bytes
        && max_bytes > 0
    {
        return cap_foreground_artifact_stream(stream, path, max_bytes);
    }
    if let Some(path) = path {
        // Best effort, as the original's `rm(path, { force: true })`.
        let _ = std::fs::remove_file(path);
    }
    if stream.artifact_path.is_none()
        && stream.artifact_bytes.is_none()
        && stream.artifact_truncated.is_none()
    {
        return stream;
    }
    ExecutionStreamResult {
        artifact_bytes: None,
        artifact_path: None,
        artifact_truncated: None,
        ..stream
    }
}

/// `capForegroundArtifactStream`: the artifact file is cut to `max_bytes`.
fn cap_foreground_artifact_stream(
    stream: ExecutionStreamResult,
    path: Option<&str>,
    max_bytes: i64,
) -> ExecutionStreamResult {
    let Some(path) = path else {
        return stream;
    };
    if stream.artifact_bytes.is_none_or(|bytes| bytes <= max_bytes) {
        return stream;
    }
    let cut = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|file| file.set_len(max_bytes as u64));
    if cut.is_err() {
        // A failed cut must not hold up a finished command; the real artifact facts stay.
        return stream;
    }
    ExecutionStreamResult {
        artifact_bytes: Some(max_bytes),
        artifact_truncated: Some(true),
        ..stream
    }
}

/// The fields of [`NodeExecutionAdapterBase::create_result`].
pub(crate) struct ResultParts {
    pub(crate) status: ExecutionStatus,
    pub(crate) started_at: i64,
    pub(crate) completed_at: i64,
    pub(crate) stdout: ExecutionStreamResult,
    pub(crate) stderr: ExecutionStreamResult,
    pub(crate) timed_out: bool,
    pub(crate) cancelled: bool,
    pub(crate) pid: Option<i64>,
    pub(crate) exit_code: Option<i64>,
    pub(crate) signal: Option<String>,
    pub(crate) error: Option<ExecutionFailure>,
    pub(crate) resolved_cwd: Option<String>,
}

/// An empty stream result.
pub(crate) fn empty_stream() -> ExecutionStreamResult {
    ExecutionStreamResult {
        text: String::new(),
        bytes: 0,
        truncated: false,
        artifact_path: None,
        artifact_bytes: None,
        artifact_truncated: None,
    }
}

impl NodeExecutionAdapterBase {
    /// Reports the end of an execution: `failed` for a spawn error, else `completed`.
    pub(crate) fn emit_result(&self, options: &ExecutionRunOptions, result: &ExecutionResult) {
        match (&result.status, &result.error) {
            (ExecutionStatus::SpawnError, Some(error)) => self.emit(
                options,
                &ExecutionEvent::Failed {
                    error: error.clone(),
                    timestamp: result.completed_at,
                },
            ),
            _ => self.emit(
                options,
                &ExecutionEvent::Completed {
                    result: Box::new(result.clone()),
                    timestamp: result.completed_at,
                },
            ),
        }
    }

    /// The Bash result read from its file: at most the inline limit from the start; the file
    /// stays as the artifact only when the output was truncated and the request persists on
    /// truncation, otherwise it is removed and the result names no artifact.
    pub(crate) fn read_bash_result(
        &self,
        file: &BashFileOutput,
        request: &ExecutionRequest,
        exit: &ExitState,
        output_limit_exceeded: bool,
    ) -> ExecutionStreamResult {
        let mut result = file.result(self.bash_inline_limit(request));
        let persist = if output_limit_exceeded {
            ExecutionPersistOutput::None
        } else {
            persist_output_of(request)
        };
        result = normalize_foreground_stream(result, Some(&file.path), persist);
        // Only an empty output of a failed command is diagnosed: a quiet success is not lost
        // output.
        if result.text.is_empty()
            && exit.code.is_some_and(|code| code != 0 && code != 137)
            && let Some(diagnostic) = diagnose_lost_bash_output(&file.path)
        {
            result.text = diagnostic;
        }
        result
    }

    /// The status of an ended execution.
    pub(crate) fn status_from_exit(
        &self,
        exit: &ExitState,
        timed_out: bool,
        cancelled: bool,
        output_limit_exceeded: bool,
    ) -> ExecutionStatus {
        if exit.error.is_some() {
            ExecutionStatus::SpawnError
        } else if timed_out {
            ExecutionStatus::TimedOut
        } else if cancelled {
            ExecutionStatus::Cancelled
        } else if output_limit_exceeded {
            ExecutionStatus::Failed
        } else if exit.code == Some(0) {
            ExecutionStatus::Completed
        } else {
            ExecutionStatus::Failed
        }
    }

    /// The failure of a stopped execution.
    pub(crate) fn status_failure(
        &self,
        timed_out: bool,
        cancelled: bool,
        output_limit_exceeded: bool,
        timeout_ms: i64,
    ) -> Option<ExecutionFailure> {
        if timed_out {
            return Some(failure(
                ExecutionFailureType::Timeout,
                format!(
                    "Command timed out after {}",
                    format_timeout_duration(timeout_ms as f64)
                ),
            ));
        }
        if cancelled {
            return Some(failure(
                ExecutionFailureType::Cancelled,
                "Execution cancelled".to_string(),
            ));
        }
        if output_limit_exceeded {
            return Some(failure(
                ExecutionFailureType::OutputLimit,
                "Execution output exceeded the persisted output limit".to_string(),
            ));
        }
        None
    }

    /// The result of an execution that stopped before or without a child.
    pub(crate) fn create_stopped_result(
        &self,
        started_at: i64,
        status: ExecutionStatus,
        message: &str,
    ) -> ExecutionResult {
        let completed_at = self.clock.wall_ms();
        let failure_type = match status {
            ExecutionStatus::Cancelled => ExecutionFailureType::Cancelled,
            ExecutionStatus::TimedOut => ExecutionFailureType::Timeout,
            _ => ExecutionFailureType::SpawnError,
        };
        self.create_result(ResultParts {
            status,
            started_at,
            completed_at,
            stdout: empty_stream(),
            stderr: empty_stream(),
            timed_out: status == ExecutionStatus::TimedOut,
            cancelled: status == ExecutionStatus::Cancelled,
            pid: None,
            exit_code: None,
            signal: None,
            error: Some(failure(failure_type, message.to_string())),
            resolved_cwd: None,
        })
    }

    /// The result object.
    pub(crate) fn create_result(&self, parts: ResultParts) -> ExecutionResult {
        ExecutionResult {
            status: parts.status,
            exit_code: parts.exit_code,
            signal: parts.signal,
            stdout: parts.stdout,
            stderr: parts.stderr,
            duration_ms: parts.completed_at - parts.started_at,
            timed_out: parts.timed_out,
            cancelled: parts.cancelled,
            started_at: parts.started_at,
            completed_at: parts.completed_at,
            pid: parts.pid,
            error: parts.error,
            resolved_cwd: parts.resolved_cwd,
        }
    }

    /// A failure of the given type with an error's message.
    pub(crate) fn to_failure(
        &self,
        type_: ExecutionFailureType,
        message: &str,
    ) -> ExecutionFailure {
        failure(type_, message.to_string())
    }

    /// Sends an event to the run's callback.
    pub(crate) fn emit(&self, options: &ExecutionRunOptions, event: &ExecutionEvent) {
        if let Some(on_event) = &options.on_event {
            on_event(event);
        }
    }
}

fn failure(type_: ExecutionFailureType, message: String) -> ExecutionFailure {
    ExecutionFailure {
        type_,
        message,
        cause: None,
    }
}

/// `normalizeBashBackgroundLifecycleForegroundStream` without an artifact budget: keeps the
/// artifact when the request persists it (`always` with an artifact, `on_truncate` when
/// truncated), else removes the file and the artifact fields.
pub(crate) fn normalize_foreground_stream(
    stream: ExecutionStreamResult,
    path: Option<&str>,
    persist: ExecutionPersistOutput,
) -> ExecutionStreamResult {
    let keep_artifact = match persist {
        ExecutionPersistOutput::Always => stream.artifact_path.is_some(),
        ExecutionPersistOutput::OnTruncate => stream.truncated,
        ExecutionPersistOutput::None => false,
    };
    // A Bash file keeps the whole raw output; only generic pipe executions apply an artifact
    // budget at settlement.
    if keep_artifact {
        return stream;
    }
    if let Some(path) = path {
        // Clean-up is best effort; the result hides the redundant path either way.
        let _ = std::fs::remove_file(path);
    }
    ExecutionStreamResult {
        artifact_bytes: None,
        artifact_path: None,
        artifact_truncated: None,
        ..stream
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::execution_adapter_types::NodeExecutionAdapterOptions;

    #[test]
    fn statuses_and_failures() {
        let adapter = NodeExecutionAdapterBase::new(NodeExecutionAdapterOptions {
            output_root_dir: Some("/nonexistent-polybius-root".to_string()),
            ..NodeExecutionAdapterOptions::default()
        });
        let exit = |code: Option<i64>| ExitState {
            code,
            signal: None,
            error: None,
        };
        assert_eq!(
            adapter.status_from_exit(&exit(Some(0)), false, false, false),
            ExecutionStatus::Completed
        );
        assert_eq!(
            adapter.status_from_exit(&exit(Some(2)), false, false, false),
            ExecutionStatus::Failed
        );
        assert_eq!(
            adapter.status_from_exit(&exit(Some(143)), true, false, false),
            ExecutionStatus::TimedOut
        );
        assert_eq!(
            adapter.status_from_exit(&exit(Some(137)), false, true, false),
            ExecutionStatus::Cancelled
        );
        assert_eq!(
            adapter
                .status_failure(true, false, false, 2_000)
                .unwrap()
                .message,
            "Command timed out after 2s"
        );
        assert_eq!(
            adapter
                .status_failure(false, true, false, 0)
                .unwrap()
                .message,
            "Execution cancelled"
        );
        let stopped = adapter.create_stopped_result(
            0,
            ExecutionStatus::Cancelled,
            "Execution cancelled before spawn",
        );
        assert!(stopped.cancelled && !stopped.timed_out);
        assert_eq!(
            stopped.error.unwrap().type_,
            ExecutionFailureType::Cancelled
        );
        let kept = normalize_foreground_stream(
            ExecutionStreamResult {
                truncated: true,
                artifact_path: Some("/nonexistent-polybius-root/x".to_string()),
                ..empty_stream()
            },
            None,
            ExecutionPersistOutput::OnTruncate,
        );
        assert!(kept.artifact_path.is_some());
        let dropped = normalize_foreground_stream(
            ExecutionStreamResult {
                artifact_path: Some("/nonexistent-polybius-root/x".to_string()),
                artifact_bytes: Some(3),
                ..empty_stream()
            },
            None,
            ExecutionPersistOutput::OnTruncate,
        );
        assert_eq!(dropped, empty_stream());
        adapter.close();
    }
}
