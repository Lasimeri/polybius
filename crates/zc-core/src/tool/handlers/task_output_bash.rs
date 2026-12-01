//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/task-output-bash.ts`: what TaskOutput
//! shows of a background Bash task: its standard output and standard error from the files the
//! execution port names (the first 30,000 bytes while it runs, the last 8 MiB once it ended),
//! else the snapshot's text, and the exit code.
//!
//! Differences: blocking reads; the snapshot comes from the context's execution port when it
//! has `getBackgroundTask`. Bytes become text as Node's `toString("utf8")` makes it.

use std::fs::File;
use std::io::Read;

use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionSnapshot, ExecutionOptionalMethod,
};
use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
use zc_contracts::tools::task_output::TaskOutputTask;

use super::task_output_projection::{base_task, throw_if_aborted};
use crate::runtime_task::registry::RuntimeTaskSnapshot;
use crate::tool::types::{ToolError, ToolExecutionContext};

/// How a Bash task's files are read (`ProjectBashTaskOptions`).
pub struct ProjectBashTaskOptions<'a> {
    /// Reads an ended task's file.
    pub read_output_file: &'a dyn Fn(Option<&str>) -> Result<TaskOutputFileRead, ToolError>,
    /// How much of a running task's file is read from its start.
    pub running_output_prefix_bytes: u64,
}

/// One file read (`TaskOutputFileRead`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskOutputFileRead {
    /// The file could be read.
    pub available: bool,
    /// What was read.
    pub content: String,
    /// Not all of it.
    pub truncated: bool,
}

impl TaskOutputFileRead {
    /// No file.
    pub fn unavailable() -> TaskOutputFileRead {
        TaskOutputFileRead {
            available: false,
            content: String::new(),
            truncated: false,
        }
    }
}

/// `BashOutputPart`.
struct BashOutputPart {
    content: String,
    path: Option<String>,
}

/// `projectBashTask`.
pub fn project_bash_task(
    task: &RuntimeTaskSnapshot,
    context: &ToolExecutionContext,
    options: &ProjectBashTaskOptions<'_>,
) -> Result<TaskOutputTask, ToolError> {
    let snapshot = context
        .execution_port
        .as_ref()
        .filter(|port| port.implements(ExecutionOptionalMethod::GetBackgroundTask))
        .and_then(|port| port.get_background_task(&task.task_id).ok().flatten());
    let (output, output_file) = match &snapshot {
        Some(snapshot) => project_bash_snapshot(snapshot, task, context, options)?,
        None => project_fallback_task_file(task.output_file.as_deref(), options)?,
    };
    let exit_code = snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.result.as_ref())
        .and_then(|result| result.exit_code)
        .or(task.exit_code);
    Ok(TaskOutputTask {
        output,
        exit_code: match exit_code {
            Some(code) => zc_json::Maybe::Value(code),
            None => zc_json::Maybe::Null,
        },
        output_file,
        ..base_task(task)
    })
}

fn project_bash_snapshot(
    snapshot: &BackgroundExecutionSnapshot,
    task: &RuntimeTaskSnapshot,
    context: &ToolExecutionContext,
    options: &ProjectBashTaskOptions<'_>,
) -> Result<(String, Option<String>), ToolError> {
    let result = snapshot.result.as_ref();
    let stdout_path = snapshot
        .output_path
        .clone()
        .or_else(|| task.output_file.clone())
        .or_else(|| snapshot.stdout_persisted_output_path.clone())
        .or_else(|| result.and_then(|result| result.stdout.artifact_path.clone()));
    let stderr_path = snapshot
        .stderr_persisted_output_path
        .clone()
        .or_else(|| result.and_then(|result| result.stderr.artifact_path.clone()));
    let running_read = |path: Option<&str>| {
        read_running_bash_output_file(path, context, options.running_output_prefix_bytes)
    };
    let read_output_file: &dyn Fn(Option<&str>) -> Result<TaskOutputFileRead, ToolError> =
        if task.status == SubagentTaskStatus::Running {
            &running_read
        } else {
            options.read_output_file
        };
    let stdout = read_bash_output_part(
        stdout_path,
        result
            .map(|result| result.stdout.text.clone())
            .or_else(|| snapshot.stdout_tail.clone())
            .unwrap_or_default(),
        read_output_file,
    )?;
    let stderr = match &stderr_path {
        Some(path) if stdout.path.as_deref() == Some(path.as_str()) => BashOutputPart {
            content: String::new(),
            path: Some(path.clone()),
        },
        _ => read_bash_output_part(
            stderr_path.clone(),
            result
                .map(|result| result.stderr.text.clone())
                .or_else(|| snapshot.stderr_tail.clone())
                .unwrap_or_default(),
            read_output_file,
        )?,
    };
    let output = [stdout.content.as_str(), stderr.content.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let truthy = |path: &Option<String>| path.clone().filter(|path| !path.is_empty());
    let output_file = match truthy(&stdout.path) {
        Some(path) if stderr.content.is_empty() || stderr.path == stdout.path => Some(path),
        _ if stdout.content.is_empty() => truthy(&stderr.path),
        _ => None,
    };
    Ok((output, output_file))
}

fn read_bash_output_part(
    path: Option<String>,
    fallback: String,
    read_output_file: &dyn Fn(Option<&str>) -> Result<TaskOutputFileRead, ToolError>,
) -> Result<BashOutputPart, ToolError> {
    let read = read_output_file(path.as_deref())?;
    if read.available {
        return Ok(BashOutputPart {
            content: read.content,
            path: path.filter(|path| !path.is_empty()),
        });
    }
    Ok(BashOutputPart {
        content: fallback,
        path: None,
    })
}

fn project_fallback_task_file(
    output_file: Option<&str>,
    options: &ProjectBashTaskOptions<'_>,
) -> Result<(String, Option<String>), ToolError> {
    let read = (options.read_output_file)(output_file)?;
    let output_file = output_file
        .filter(|file| !file.is_empty() && read.available)
        .map(str::to_string);
    Ok((read.content, output_file))
}

/// `readRunningBashOutputFile`: a running task's file from its start (the model sees the
/// beginning; TaskOutput's character budget applies afterwards).
fn read_running_bash_output_file(
    output_file: Option<&str>,
    context: &ToolExecutionContext,
    max_bytes: u64,
) -> Result<TaskOutputFileRead, ToolError> {
    let Some(output_file) = output_file.filter(|file| !file.is_empty()) else {
        return Ok(TaskOutputFileRead::unavailable());
    };
    throw_if_aborted(&context.cancel)?;
    let read = || -> std::io::Result<(u64, Vec<u8>)> {
        let file = File::open(output_file)?;
        let size = file.metadata()?.len();
        let mut buffer = Vec::new();
        file.take(size.min(max_bytes)).read_to_end(&mut buffer)?;
        Ok((size, buffer))
    };
    let Ok((size, buffer)) = read() else {
        throw_if_aborted(&context.cancel)?;
        return Ok(TaskOutputFileRead::unavailable());
    };
    throw_if_aborted(&context.cancel)?;
    Ok(TaskOutputFileRead {
        available: true,
        truncated: size > buffer.len() as u64,
        content: String::from_utf8_lossy(&buffer).into_owned(),
    })
}
