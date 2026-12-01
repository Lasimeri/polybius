//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/task-output-projection.ts`: what
//! TaskOutput shows of a registry task (`projectTask` and its agent and workflow run branches),
//! the tail read of an output file, and the compact file size.
//!
//! Differences: files are read with `std::fs` (the original uses `node:fs` directly too, not the
//! file-system port); an abort is the call's cancel token, and `throwIfAborted` returns the
//! error instead of throwing it. Byte buffers become text as Node's `toString("utf8")` makes it
//! (an invalid or cut sequence becomes U+FFFD).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use zc_contracts::errors::index::{CoreErrorType, create_core_error};
use zc_contracts::tools::agent::AgentOutput;
use zc_contracts::tools::task_output::TaskOutputTask;
use zc_json::number::to_fixed;
use zc_rt::CancelToken;

use super::task_output_bash::{ProjectBashTaskOptions, TaskOutputFileRead, project_bash_task};
use crate::runtime_task::registry::{RuntimeTaskSnapshot, RuntimeTaskType};
use crate::tool::types::{ToolError, ToolExecutionContext};

const TASK_OUTPUT_FILE_TAIL_BYTES: u64 = 8 * 1024 * 1024;
const TASK_OUTPUT_RUNNING_BASH_PREFIX_BYTES: u64 = 30_000;

/// `formatCompactFileSize`: bytes, then KB, MB, GB with one decimal (a trailing `.0` dropped).
pub fn format_compact_file_size(size: f64) -> String {
    let kilobytes = size / 1024.0;
    if kilobytes < 1.0 {
        return format!("{} bytes", zc_json::number::to_js_string(size));
    }
    if kilobytes < 1024.0 {
        return format!("{}KB", trim_single_decimal(kilobytes));
    }
    let megabytes = kilobytes / 1024.0;
    if megabytes < 1024.0 {
        return format!("{}MB", trim_single_decimal(megabytes));
    }
    format!("{}GB", trim_single_decimal(megabytes / 1024.0))
}

fn trim_single_decimal(value: f64) -> String {
    let fixed = to_fixed(value, 1);
    match fixed.strip_suffix(".0") {
        Some(whole) => whole.to_string(),
        None => fixed,
    }
}

/// `projectTask`.
pub fn project_task(
    task: &RuntimeTaskSnapshot,
    context: &ToolExecutionContext,
) -> Result<TaskOutputTask, ToolError> {
    match task.type_ {
        RuntimeTaskType::LocalBash => project_bash_task(
            task,
            context,
            &ProjectBashTaskOptions {
                read_output_file: &|output_file| {
                    read_task_output_file_snapshot(output_file, context)
                },
                running_output_prefix_bytes: TASK_OUTPUT_RUNNING_BASH_PREFIX_BYTES,
            },
        ),
        RuntimeTaskType::LocalAgent => project_agent_task(task, context),
        RuntimeTaskType::LocalDynamicWorkflow => project_dynamic_workflow_task(task, context),
        RuntimeTaskType::LocalWorkflow | RuntimeTaskType::MonitorMcp => {
            let output = read_task_output_file(task.output_file.as_deref(), context)?;
            Ok(TaskOutputTask {
                output,
                output_file: task.output_file.clone().filter(|file| !file.is_empty()),
                ..base_task(task)
            })
        }
    }
}

/// The fields every projection has (`exitCode` absent).
pub(crate) fn base_task(task: &RuntimeTaskSnapshot) -> TaskOutputTask {
    TaskOutputTask {
        task_id: task.task_id.clone(),
        task_type: task.type_.as_str().to_string(),
        status: serde_json::to_value(task.status)
            .ok()
            .and_then(|status| status.as_str().map(str::to_string))
            .unwrap_or_default(),
        description: task.description.clone(),
        output: String::new(),
        exit_code: zc_json::Maybe::Absent,
        error: None,
        prompt: None,
        result: None,
        output_file: None,
    }
}

/// A workflow run reads the `resultText` stored at its terminal update first (the output file
/// may miss the result), the file as the fallback.
fn project_dynamic_workflow_task(
    task: &RuntimeTaskSnapshot,
    context: &ToolExecutionContext,
) -> Result<TaskOutputTask, ToolError> {
    let output = match &task.result_text {
        Some(text) => text.clone(),
        None => read_task_output_file(task.output_file.as_deref(), context)?,
    };
    Ok(TaskOutputTask {
        output,
        output_file: task.output_file.clone().filter(|file| !file.is_empty()),
        result: task.result_text.clone(),
        error: task.error.clone().filter(|error| !error.is_empty()),
        ..base_task(task)
    })
}

fn project_agent_task(
    task: &RuntimeTaskSnapshot,
    context: &ToolExecutionContext,
) -> Result<TaskOutputTask, ToolError> {
    let disk_output = read_task_output_file(task.output_file.as_deref(), context)?;
    let clean_result = match &task.output {
        Some(AgentOutput::Completed { content, .. }) => content
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    let output = if clean_result.is_empty() {
        disk_output
    } else {
        clean_result
    };
    Ok(TaskOutputTask {
        output_file: task.output_file.clone().filter(|file| !file.is_empty()),
        prompt: task.prompt.clone().filter(|prompt| !prompt.is_empty()),
        result: Some(output.clone()).filter(|output| !output.is_empty()),
        error: task.error.clone().filter(|error| !error.is_empty()),
        output,
        ..base_task(task)
    })
}

fn read_task_output_file(
    output_file: Option<&str>,
    context: &ToolExecutionContext,
) -> Result<String, ToolError> {
    Ok(read_task_output_file_snapshot(output_file, context)?.content)
}

/// `readTaskOutputFileSnapshot`: the last 8 MiB of the file, with
/// `[<n>KB of earlier output omitted]` in front when it is longer; an unreadable file is
/// unavailable.
pub(crate) fn read_task_output_file_snapshot(
    output_file: Option<&str>,
    context: &ToolExecutionContext,
) -> Result<TaskOutputFileRead, ToolError> {
    let Some(output_file) = output_file.filter(|file| !file.is_empty()) else {
        return Ok(TaskOutputFileRead::unavailable());
    };
    throw_if_aborted(&context.cancel)?;
    let read = || -> std::io::Result<(u64, Vec<u8>)> {
        let mut file = File::open(output_file)?;
        let size = file.metadata()?.len();
        let bytes_to_read = size.min(TASK_OUTPUT_FILE_TAIL_BYTES);
        let mut buffer = Vec::with_capacity(usize::try_from(bytes_to_read).unwrap_or(0));
        if bytes_to_read > 0 {
            file.seek(SeekFrom::Start(size - bytes_to_read))?;
            file.take(bytes_to_read).read_to_end(&mut buffer)?;
        }
        Ok((size, buffer))
    };
    let Ok((size, buffer)) = read() else {
        throw_if_aborted(&context.cancel)?;
        return Ok(TaskOutputFileRead::unavailable());
    };
    if buffer.is_empty() && size == 0 {
        return Ok(TaskOutputFileRead {
            available: true,
            content: String::new(),
            truncated: false,
        });
    }
    throw_if_aborted(&context.cancel)?;
    let omitted = size - buffer.len() as u64;
    let content = String::from_utf8_lossy(&buffer).into_owned();
    Ok(TaskOutputFileRead {
        available: true,
        content: if omitted > 0 {
            // `Math.round` of a positive number.
            let kilobytes = (omitted as f64 / 1024.0 + 0.5).floor();
            format!(
                "[{}KB of earlier output omitted]\n{content}",
                zc_json::number::to_js_string(kilobytes)
            )
        } else {
            content
        },
        truncated: omitted > 0,
    })
}

/// `throwIfAborted`: the call was cancelled (`Task output wait aborted`).
pub fn throw_if_aborted(cancel: &CancelToken) -> Result<(), ToolError> {
    if !cancel.is_cancelled() {
        return Ok(());
    }
    Err(Box::new(create_core_error(
        CoreErrorType::ToolCancelled,
        "Task output wait aborted",
        None,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// compactSize, printed by the original (`./x js lanes/t2/task_tools_probe.ts`).
    #[test]
    fn compact_sizes_equal_the_original() {
        let sizes = [
            0.0,
            1.0,
            1023.0,
            1024.0,
            1536.0,
            10239.0,
            10240.0,
            1_048_575.0,
            1_048_576.0,
            5_767_168.0,
            1_073_741_824.0,
            1_610_612_736.0,
            1_099_511_627_776.0,
        ];
        let expected = [
            "0 bytes",
            "1 bytes",
            "1023 bytes",
            "1KB",
            "1.5KB",
            "10KB",
            "10KB",
            "1024KB",
            "1MB",
            "5.5MB",
            "1GB",
            "1.5GB",
            "1024GB",
        ];
        let got: Vec<String> = sizes
            .iter()
            .map(|size| format_compact_file_size(*size))
            .collect();
        assert_eq!(got, expected);
    }
}
