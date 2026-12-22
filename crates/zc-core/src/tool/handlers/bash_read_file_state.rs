//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-read-file-state.ts` (200
//! lines): the read-file-state side effects of a Bash call. A command that looks like a
//! formatter or fixer (`WRITE_COMMAND_MARKERS`) and changed files the model read earlier gets a
//! stale hint on its output; a read-only command that printed whole files or line ranges
//! (`collectBashReadFileSources`) back-fills the read-file state as if Read had been used.
//!
//! Differences:
//! - The original runs the stats and reads concurrently (`Promise.all`); here they run one
//!   after the other, in the same order, with the same per-entry outcome.
//! - The read-file state is the context's `Mutex`; the lock is taken for each lookup and set,
//!   never across a port call.
//! - `createBashReadFileStateTrace` is `create_read_trace` of read.rs (the same five fields).
//! - `isBashProviderErrorStatus` takes the output as JSON (bash_semantics.rs), so the output is
//!   serialized for that check.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use zc_contracts::interfaces::execution_port::ExecutionResult;
use zc_contracts::interfaces::file_system_port::{
    FileSystemNodeKind, FileSystemOperationOptions, FileSystemReadTextRequest,
    FileSystemStatRequest, FileSystemStatResult,
};
use zc_contracts::tools::bash::BashOutput;
use zc_regex::JsRegex;

use crate::tool::handlers::bash_read_file_sources::{
    collect_bash_read_file_sources, select_read_content,
};
use crate::tool::handlers::bash_semantics::is_bash_provider_error_status;
use crate::tool::handlers::read::create_read_trace;
use crate::tool::path_normalization::{ToolPathPlatform, posix_relative};
use crate::tool::path_policy::{
    ToolPathOperation, ToolWorkspacePathOptions, resolve_workspace_path,
};
use crate::tool::read_file_state::{
    create_read_file_state_key, find_latest_read_file_state, normalize_read_file_state_mtime_ms,
};
use crate::tool::types::{ReadFileStateEntry, ToolExecutionContext};

const MAX_BASH_READ_STATE_FILE_BYTES: i64 = 10 * 1024 * 1024;
const MAX_STALE_HINT_DISPLAY_PATHS: usize = 5;

/// `WRITE_COMMAND_MARKERS`.
fn write_command_markers() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    SLOT.get_or_init(|| {
        let pattern = [
            "--write",
            "--fix",
            "--in-place",
            "--auto-correct",
            r"\brun\s+format\b",
            r"\brun\s+fix\b",
            r"\b(yarn|pnpm)\s+format\b",
            r"\blint:file\b",
            r"\blint:fix\b",
            r"\bblack\b",
            r"\bisort\b",
            r"\bruff\s+format\b",
            r"\bcargo\s+(fmt|fix)\b",
            r"\brustfmt\b",
            r"\bgo\s+fmt\b",
            r"\bterraform\s+fmt\b",
            r"\bdprint\s+fmt\b",
            r"\bswiftformat\b",
            r"\bphpcbf\b",
        ]
        .join("|");
        JsRegex::new(&pattern, "").expect("the pattern is a valid expression")
    })
}

/// `BashReadFileStateEffectsInput`.
pub struct BashReadFileStateEffectsInput<'a> {
    pub command: &'a str,
    pub context: &'a ToolExecutionContext,
    pub output: &'a mut BashOutput,
    pub result: &'a ExecutionResult,
}

/// `applyBashReadFileStateEffects(input)`.
pub fn apply_bash_read_file_state_effects(input: BashReadFileStateEffectsInput<'_>) {
    if let Some(stale_hint) = create_stale_read_file_state_hint(&input) {
        input.output.stale_read_file_state_hint = Some(stale_hint);
    }
    backfill_read_file_state_from_bash(&input);
}

/// `createStaleReadFileStateHint(input)`.
fn create_stale_read_file_state_hint(input: &BashReadFileStateEffectsInput<'_>) -> Option<String> {
    if should_skip_bash_read_file_state_effects(input.output) {
        return None;
    }
    if !write_command_markers().is_match(input.command) {
        return None;
    }
    let file_system_port = input.context.file_system_port.as_deref()?;
    let read_file_state = input.context.read_file_state.as_ref()?;

    let entries: Vec<(String, Option<f64>)> = read_file_state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .values()
        .map(|entry| (entry.path.clone(), entry.mtime_ms))
        .collect();
    let trace = create_read_trace(input.context);
    // The original's `Set` keeps first-insertion order; the paths are collected in entry order.
    let mut changed_paths: Vec<String> = Vec::new();
    let mut seen = BTreeSet::new();
    for (path, mtime_ms) in entries {
        let Some(entry_mtime_ms) = normalize_read_file_state_mtime_ms(mtime_ms) else {
            continue;
        };
        let Ok(stat) = file_system_port.stat(
            &FileSystemStatRequest {
                path: path.clone(),
                trace: Some(trace.clone()),
            },
            &FileSystemOperationOptions::default(),
            &input.context.cancel,
        ) else {
            continue;
        };
        let Some(current_mtime_ms) = current_stat_mtime_ms(&stat) else {
            continue;
        };
        if current_mtime_ms > input.result.started_at as f64
            && current_mtime_ms > entry_mtime_ms
            && seen.insert(path.clone())
        {
            changed_paths.push(path);
        }
    }

    if changed_paths.is_empty() {
        return None;
    }
    Some(format_stale_read_file_state_hint(
        &changed_paths,
        &input.context.working_directory,
    ))
}

/// `backfillReadFileStateFromBash(input)`.
fn backfill_read_file_state_from_bash(input: &BashReadFileStateEffectsInput<'_>) {
    if should_skip_bash_read_file_state_effects(input.output) {
        return;
    }
    if input.output.stdout_truncated == Some(true) {
        return;
    }
    let (Some(file_system_port), Some(read_file_state)) = (
        input.context.file_system_port.as_deref(),
        input.context.read_file_state.as_ref(),
    ) else {
        return;
    };

    let sources: Vec<_> = collect_bash_read_file_sources(input.command)
        .into_iter()
        .filter(|source| {
            source.requires_exit_zero != Some(true) || input.result.exit_code == Some(0)
        })
        .collect();
    if sources.is_empty() {
        return;
    }

    let trace = create_read_trace(input.context);
    for source in &sources {
        let Ok(resolved_path) = resolve_workspace_path(ToolWorkspacePathOptions {
            input_path: &source.file_path,
            operation: ToolPathOperation::Read,
            working_directory: &input.context.working_directory,
            workspace_root: &input.context.workspace_root,
        }) else {
            // The original's `resolveWorkspacePath` throws here, which rejects the whole effect.
            return;
        };
        {
            let state = read_file_state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if find_latest_read_file_state(Some(&state), &resolved_path, ToolPathPlatform::Posix)
                .is_some()
            {
                continue;
            }
        }

        let Ok(stat) = file_system_port.stat(
            &FileSystemStatRequest {
                path: resolved_path.clone(),
                trace: Some(trace.clone()),
            },
            &FileSystemOperationOptions::default(),
            &input.context.cancel,
        ) else {
            continue;
        };
        if stat.kind != FileSystemNodeKind::File {
            continue;
        }
        if stat.size_bytes > MAX_BASH_READ_STATE_FILE_BYTES {
            continue;
        }
        if input.context.cancel.is_cancelled() {
            continue;
        }

        let Ok(read) = file_system_port.read_text_file(
            &FileSystemReadTextRequest {
                path: resolved_path.clone(),
                encoding: None,
                max_bytes: Some(MAX_BASH_READ_STATE_FILE_BYTES),
                trace: Some(trace.clone()),
            },
            &FileSystemOperationOptions::default(),
            &input.context.cancel,
        ) else {
            continue;
        };
        if read.truncated {
            continue;
        }
        let Some(selected) = select_read_content(&read.content, source) else {
            continue;
        };

        let read_revision = read.revision.as_ref();
        let stat_revision = stat.revision.as_ref();
        let entry = ReadFileStateEntry {
            path: resolved_path.clone(),
            content: selected.content,
            offset: selected.offset,
            limit: selected.limit,
            is_partial_view: false,
            read_at: now_ms(),
            source_tool: None,
            revision_id: read_revision
                .map(|revision| revision.id.clone())
                .or_else(|| stat_revision.map(|revision| revision.id.clone())),
            mtime_ms: normalize_read_file_state_mtime_ms(
                read_revision
                    .and_then(|revision| revision.mtime_ms)
                    .or_else(|| stat_revision.and_then(|revision| revision.mtime_ms))
                    .or(stat.mtime_ms),
            ),
            size_bytes: Some(
                read_revision
                    .and_then(|revision| revision.size_bytes)
                    .or_else(|| stat_revision.and_then(|revision| revision.size_bytes))
                    .unwrap_or(stat.size_bytes),
            ),
        };
        read_file_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .set(
                create_read_file_state_key(
                    &resolved_path,
                    Some(selected.offset.unwrap_or(1)),
                    selected.limit,
                    ToolPathPlatform::Posix,
                ),
                entry,
            );
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// `shouldSkipBashReadFileStateEffects(output)`.
fn should_skip_bash_read_file_state_effects(output: &BashOutput) -> bool {
    output.background_task_id.is_some()
        || output.is_image == Some(true)
        || output.interrupted
        || serde_json::to_value(output).is_ok_and(|value| is_bash_provider_error_status(&value))
}

/// `currentStatMtimeMs(stat)`.
fn current_stat_mtime_ms(stat: &FileSystemStatResult) -> Option<f64> {
    normalize_read_file_state_mtime_ms(
        stat.revision
            .as_ref()
            .and_then(|revision| revision.mtime_ms)
            .or(stat.mtime_ms),
    )
}

/// `formatStaleReadFileStateHint(paths, workingDirectory)`.
fn format_stale_read_file_state_hint(paths: &[String], working_directory: &str) -> String {
    let display_paths: Vec<String> = paths
        .iter()
        .take(MAX_STALE_HINT_DISPLAY_PATHS)
        .map(|path| {
            let relative = posix_relative(working_directory, path);
            if relative.is_empty() {
                path.clone()
            } else {
                relative
            }
        })
        .collect();
    let hidden_count = paths.len() as i64 - MAX_STALE_HINT_DISPLAY_PATHS as i64;
    let hidden_suffix = if hidden_count > 0 {
        format!(" and {hidden_count} more")
    } else {
        String::new()
    };
    let file_word = if paths.len() == 1 { "file" } else { "files" };
    format!(
        "[This command modified {} {file_word} you've previously read: {}{hidden_suffix}. Call Read before editing.]",
        paths.len(),
        display_paths.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t7/bash_read_probe.ts, lines `hint*`.
    #[test]
    fn the_stale_hint_answers_as_the_original() {
        assert_eq!(
            format_stale_read_file_state_hint(&["/w/a.ts".to_string()], "/w"),
            "[This command modified 1 file you've previously read: a.ts. Call Read before editing.]"
        );
        let many: Vec<String> = (1..=7).map(|n| format!("/w/src/f{n}.ts")).collect();
        assert_eq!(
            format_stale_read_file_state_hint(&many, "/w"),
            "[This command modified 7 files you've previously read: src/f1.ts, src/f2.ts, src/f3.ts, src/f4.ts, src/f5.ts and 2 more. Call Read before editing.]"
        );
        assert!(write_command_markers().is_match("cargo fmt --all"));
        assert!(write_command_markers().is_match("npx prettier --write ."));
        assert!(!write_command_markers().is_match("cargo build"));
    }
}
