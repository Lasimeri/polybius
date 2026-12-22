//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/file-rewind.ts` (717 lines), whole,
//! in the original's order: the `file_summary_rewind` preview and apply of the file panel
//! (`previewWorkspaceFileRewind`, `applyWorkspaceFileRewind` with its write journal and
//! compensation) and their plan.
//!
//! `resolveCheckpointAfterContent` is shared with the workspace fork as
//! `workspace_fork::checkpoint_after_state` (decision D9.3); this file maps its three answers
//! back to the original's `string | null | undefined`. `hashContent` is the SHA-256 hex of the
//! UTF-8 text (no hashing crate in the allowlist: a private FIPS 180-4 implementation below).
//! `compareByPath` (`localeCompare`) is the ICU root collation for the characters a path holds
//! (see `locale_compare_path`).

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

use serde_json::json;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemOperationOptions, FileSystemReadTextRequest,
    FileSystemRemoveFileRequest, FileSystemWriteTextRequest,
};
use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactReadRequest;
use zc_contracts::rewind::index::{
    CheckpointCreatedPayload, RewindScope, RewindStrategy, WorkspaceCheckpointArtifact,
    parse_workspace_checkpoint_artifact,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::{get_current_trace_context, resolve_path, trace_log_context};
use crate::runtime::helpers::rewind::rewind_on_runtime::{
    contracts_error, select_checkpoint_for_rewind, select_checkpoints_for_messages,
};
use crate::runtime::helpers::turn_errors::throw_if_turn_aborted;
use crate::runtime::internal_turn_methods::{
    ApplyWorkspaceFileRewindOptions, PreviewWorkspaceFileRewindOptions,
};
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::workspace_fork::{CheckpointAfterState, checkpoint_after_state};
use crate::runtime::types::{
    RuntimeError, WorkspaceFileRewindAction, WorkspaceFileRewindApplyResult,
    WorkspaceFileRewindIgnoredFile, WorkspaceFileRewindIgnoredReason, WorkspaceFileRewindPreview,
    WorkspaceFileRewindSafeFile, WorkspaceFileRewindUnsafeFile, WorkspaceFileRewindUnsafeReason,
};

/// `PlannedFileState`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedFileState {
    content: Option<String>,
    exists: bool,
    hash: String,
}

/// The failure branch of `readCurrentFileState` (`{ message?, reason: "file_read_failed" }`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileReadFailure {
    message: String,
}

/// `FileCheckpointOperation`.
#[derive(Debug, Clone)]
struct FileCheckpointOperation {
    action: WorkspaceFileRewindAction,
    after_content: Option<String>,
    before_content: Option<String>,
    checkpoint: CheckpointCreatedPayload,
    path: String,
    tool_name: String,
}

/// `WorkspaceFileRewindPlan`.
#[derive(Debug, Clone)]
struct WorkspaceFileRewindPlan {
    preview: WorkspaceFileRewindPreview,
    operations: Vec<FileCheckpointOperation>,
}

/// `FileAggregate.unsafe`.
#[derive(Debug, Clone, Default)]
struct UnsafeDetail {
    current_hash: Option<String>,
    expected_hash: Option<String>,
    message: Option<String>,
    reason: Option<WorkspaceFileRewindUnsafeReason>,
}

/// `FileAggregate` (`toolNames` a sorted set: every reader sorts it).
#[derive(Debug, Clone)]
struct FileAggregate {
    action: WorkspaceFileRewindAction,
    operation_count: u64,
    path: String,
    tool_names: BTreeSet<String>,
    unsafe_: Option<UnsafeDetail>,
}

/// `IgnoredFileAggregate`.
#[derive(Debug, Clone)]
struct IgnoredFileAggregate {
    operation_count: u64,
    path: String,
    tool_names: BTreeSet<String>,
}

/// A `Map<string, T>` in insertion order (the original iterates its maps).
#[derive(Debug, Clone)]
struct OrderedMap<T> {
    keys: Vec<String>,
    values: HashMap<String, T>,
}

impl<T> Default for OrderedMap<T> {
    fn default() -> Self {
        OrderedMap {
            keys: Vec::new(),
            values: HashMap::new(),
        }
    }
}

impl<T> OrderedMap<T> {
    fn get_mut(&mut self, key: &str) -> Option<&mut T> {
        self.values.get_mut(key)
    }
    fn contains(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }
    fn set(&mut self, key: &str, value: T) {
        if self.values.insert(key.to_string(), value).is_none() {
            self.keys.push(key.to_string());
        }
    }
    fn delete(&mut self, key: &str) {
        if self.values.remove(key).is_some() {
            self.keys.retain(|existing| existing != key);
        }
    }
    fn into_values(mut self) -> Vec<T> {
        self.keys
            .iter()
            .filter_map(|key| self.values.remove(key))
            .collect()
    }
}

/// The target fields shared by preview and apply.
struct PlanTarget<'a> {
    abort_signal: Option<&'a CancelToken>,
    target_checkpoint_id: Option<&'a str>,
    target_message_id: Option<&'a MessageId>,
    target_message_ids: Option<&'a [MessageId]>,
    target_turn_id: Option<&'a str>,
}

fn trace_or_default(runtime: &AgentRuntime, trace_context: Option<TraceContext>) -> TraceContext {
    trace_context
        .or_else(get_current_trace_context)
        .unwrap_or_else(|| runtime.lock().root_trace_context.clone())
}

/// `previewWorkspaceFileRewind(options = {})`.
pub fn preview_workspace_file_rewind(
    runtime: &AgentRuntime,
    options: Option<PreviewWorkspaceFileRewindOptions>,
) -> Result<WorkspaceFileRewindPreview, RuntimeError> {
    let options = options.unwrap_or_default();
    let trace_context = trace_or_default(runtime, options.trace_context.clone());
    let plan = build_workspace_file_rewind_plan(
        runtime,
        &PlanTarget {
            abort_signal: options.abort_signal.as_ref(),
            target_checkpoint_id: options.target_checkpoint_id.as_deref(),
            target_message_id: options.target_message_id.as_ref(),
            target_message_ids: options.target_message_ids.as_deref(),
            target_turn_id: options.target_turn_id.as_deref(),
        },
        &trace_context,
    )?;
    Ok(plan.preview)
}

fn workspace_unsafe_file(message: String) -> WorkspaceFileRewindUnsafeFile {
    WorkspaceFileRewindUnsafeFile {
        current_hash: None,
        expected_hash: None,
        message: Some(message),
        operation_count: 1,
        path: "workspace".to_string(),
        reason: WorkspaceFileRewindUnsafeReason::FileReadFailed,
        tool_names: Vec::new(),
    }
}

/// `applyWorkspaceFileRewind(options = {})`: every planned write is journaled first; a failed
/// write restores the journal in reverse order, and a failed restore is an unrecoverable
/// `AggregateError`.
pub fn apply_workspace_file_rewind(
    runtime: &AgentRuntime,
    options: Option<ApplyWorkspaceFileRewindOptions>,
) -> Result<WorkspaceFileRewindApplyResult, RuntimeError> {
    let options = options.unwrap_or_default();
    let trace_context = trace_or_default(runtime, options.trace_context.clone());
    let abort_signal = options.abort_signal.as_ref();
    let plan = build_workspace_file_rewind_plan(
        runtime,
        &PlanTarget {
            abort_signal,
            target_checkpoint_id: options.target_checkpoint_id.as_deref(),
            target_message_id: options.target_message_id.as_ref(),
            target_message_ids: options.target_message_ids.as_deref(),
            target_turn_id: options.target_turn_id.as_deref(),
        },
        &trace_context,
    )?;
    if !plan.preview.can_apply {
        return Ok(WorkspaceFileRewindApplyResult {
            applied: false,
            preview: plan.preview,
            response: "File rewind was not applied because at least one file is unsafe."
                .to_string(),
        });
    }

    let (file_system_port, logger) = {
        let internal = runtime.lock();
        (internal.file_system_port.clone(), internal.logger.clone())
    };
    let Some(file_system_port) = file_system_port else {
        let mut preview = plan.preview;
        preview.can_apply = false;
        preview.unsafe_files.push(workspace_unsafe_file(
            "FileSystemPort is not configured.".to_string(),
        ));
        return Ok(WorkspaceFileRewindApplyResult {
            applied: false,
            preview,
            response: "File rewind was not applied because the file-system adapter is unavailable."
                .to_string(),
        });
    };

    let never = CancelToken::new();
    let cancel = abort_signal.unwrap_or(&never);
    let fs_options = FileSystemOperationOptions::default();
    let mut restored_files: Vec<(WorkspaceFileRewindAction, String)> = Vec::new();
    let mut journal: Vec<(String, PlannedFileState)> = Vec::new();
    let outcome = (|| -> Result<(), RuntimeError> {
        for operation in &plan.operations {
            throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;
            let state =
                read_current_file_state(runtime, &operation.path, &trace_context, abort_signal)
                    .map_err(|failure| RuntimeError::named("Error", failure.message))?;
            journal.push((operation.path.clone(), state));
            let before_content = match (&operation.action, &operation.before_content) {
                (WorkspaceFileRewindAction::Restore, Some(before_content)) => before_content,
                _ => {
                    file_system_port
                        .remove_file(
                            &FileSystemRemoveFileRequest {
                                path: operation.path.clone(),
                                missing_ok: Some(true),
                                trace: Some(trace_context.clone()),
                            },
                            &fs_options,
                            cancel,
                        )
                        .map_err(
                            crate::runtime::methods::workspace_fork::on_runtime::file_system_error,
                        )?;
                    restored_files
                        .push((WorkspaceFileRewindAction::Delete, operation.path.clone()));
                    continue;
                }
            };
            file_system_port
                .write_text_file(
                    &FileSystemWriteTextRequest {
                        path: operation.path.clone(),
                        content: before_content.clone(),
                        encoding: None,
                        line_endings: None,
                        create_parents: Some(true),
                        atomic: Some(true),
                        expected_revision: None,
                        trace: Some(trace_context.clone()),
                    },
                    &fs_options,
                    cancel,
                )
                .map_err(crate::runtime::methods::workspace_fork::on_runtime::file_system_error)?;
            restored_files.push((WorkspaceFileRewindAction::Restore, operation.path.clone()));
        }
        if let Some(commit_after_apply) = &options.commit_after_apply {
            commit_after_apply()?;
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        // A multi-file rewind used to leave a half-rewound workspace when the Nth write failed;
        // the journal restores the pre-command content in reverse write order.
        if compensate_file_rewind_journal(runtime, &journal, &trace_context).is_err() {
            return Err(RuntimeError::named(
                "AggregateError",
                "Workspace file rewind failed and compensation was incomplete",
            ));
        }
        let mut preview = plan.preview;
        preview.can_apply = false;
        preview.unsafe_files.push(WorkspaceFileRewindUnsafeFile {
            current_hash: None,
            expected_hash: None,
            message: Some(error.to_string()),
            operation_count: journal.len().max(1) as u64,
            path: journal
                .last()
                .map_or_else(|| "workspace".to_string(), |(path, _)| path.clone()),
            reason: WorkspaceFileRewindUnsafeReason::FileReadFailed,
            tool_names: Vec::new(),
        });
        return Ok(WorkspaceFileRewindApplyResult {
            applied: false,
            preview,
            response:
                "File rewind was not applied because the write failed; prior files were restored."
                    .to_string(),
        });
    }

    let last_operation = plan.operations.last();
    let target_message_id = options.target_message_id.clone().or_else(|| {
        options
            .target_message_ids
            .as_ref()
            .and_then(|ids| ids.first().cloned())
    });
    let rewind_id = format!("rewind_{}", zc_libs::ids::uuid_v4());
    let mut payload = json!({
        "rewindId": rewind_id,
        "scope": RewindScope::Workspace,
        "strategy": RewindStrategy::ActiveChain,
        "reason": "file_summary_rewind",
    });
    if let Some(id) = &target_message_id {
        payload["targetMessageId"] = json!(id);
    }
    if let Some(operation) = last_operation {
        payload["targetCheckpointId"] = json!(operation.checkpoint.checkpoint_id);
        payload["restoredSnapshotRef"] = json!(operation.checkpoint.snapshot_ref);
    }
    let event = create_event(
        runtime,
        SessionEventType::RewindTriggered,
        payload,
        &trace_context,
    );
    append_event(runtime, event, &trace_context)?;

    let safe_count = plan.preview.safe_files.len();
    if let Some(logger) = &logger {
        let mut fields = json!({
            "event": "rewind.file_summary.completed",
            "fileCount": safe_count,
            "module": "core.runtime",
            "operationCount": plan.operations.len(),
            "restoredFileCount": restored_files.len(),
            "status": "completed",
        });
        if let Some(operation) = last_operation {
            fields["targetCheckpointId"] = json!(operation.checkpoint.checkpoint_id);
        }
        if let Some(id) = &target_message_id {
            fields["targetMessageId"] = json!(id);
        }
        logger.info(
            "Workspace file summary rewind applied",
            Some(&trace_log_context(&trace_context, fields)),
        );
    }

    Ok(WorkspaceFileRewindApplyResult {
        applied: true,
        preview: plan.preview,
        response: format!(
            "Rewound {safe_count} file{} from summary checkpoints.",
            if safe_count == 1 { "" } else { "s" }
        ),
    })
}

/// `compensateFileRewindJournal(journal, traceContext)`.
fn compensate_file_rewind_journal(
    runtime: &AgentRuntime,
    journal: &[(String, PlannedFileState)],
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let Some(file_system_port) = runtime.lock().file_system_port.clone() else {
        return Err(RuntimeError::named(
            "TypeError",
            "FileSystemPort is not configured",
        ));
    };
    let never = CancelToken::new();
    let fs_options = FileSystemOperationOptions::default();
    for (path, state) in journal.iter().rev() {
        match (&state.content, state.exists) {
            (Some(content), true) => {
                file_system_port
                    .write_text_file(
                        &FileSystemWriteTextRequest {
                            path: path.clone(),
                            content: content.clone(),
                            encoding: None,
                            line_endings: None,
                            create_parents: Some(true),
                            atomic: Some(true),
                            expected_revision: None,
                            trace: Some(trace_context.clone()),
                        },
                        &fs_options,
                        &never,
                    )
                    .map_err(
                        crate::runtime::methods::workspace_fork::on_runtime::file_system_error,
                    )?;
            }
            _ => {
                file_system_port
                    .remove_file(
                        &FileSystemRemoveFileRequest {
                            path: path.clone(),
                            missing_ok: Some(true),
                            trace: Some(trace_context.clone()),
                        },
                        &fs_options,
                        &never,
                    )
                    .map_err(
                        crate::runtime::methods::workspace_fork::on_runtime::file_system_error,
                    )?;
            }
        }
    }
    Ok(())
}

fn action_of(existed_before: bool, before_content: Option<&String>) -> WorkspaceFileRewindAction {
    if existed_before && before_content.is_some() {
        WorkspaceFileRewindAction::Restore
    } else {
        WorkspaceFileRewindAction::Delete
    }
}

/// `buildWorkspaceFileRewindPlan(options)`.
fn build_workspace_file_rewind_plan(
    runtime: &AgentRuntime,
    target: &PlanTarget<'_>,
    trace_context: &TraceContext,
) -> Result<WorkspaceFileRewindPlan, RuntimeError> {
    let (artifact_store, has_file_system, event_store, session_id, workspace_root) = {
        let internal = runtime.lock();
        (
            internal.artifact_store.clone(),
            internal.file_system_port.is_some(),
            internal.event_store.clone(),
            internal.session_id.clone(),
            internal.workspace_root.clone(),
        )
    };
    let empty_plan = |unsafe_files: Vec<WorkspaceFileRewindUnsafeFile>| WorkspaceFileRewindPlan {
        preview: WorkspaceFileRewindPreview {
            can_apply: false,
            ignored_files: Vec::new(),
            safe_files: Vec::new(),
            unsafe_files,
        },
        operations: Vec::new(),
    };
    let Some(artifact_store) = artifact_store.filter(|_| has_file_system) else {
        let no_store = runtime.lock().artifact_store.is_none();
        return Ok(empty_plan(vec![WorkspaceFileRewindUnsafeFile {
            current_hash: None,
            expected_hash: None,
            message: Some(
                if no_store {
                    "ArtifactStore is not configured."
                } else {
                    "FileSystemPort is not configured."
                }
                .to_string(),
            ),
            operation_count: 1,
            path: "workspace".to_string(),
            reason: if no_store {
                WorkspaceFileRewindUnsafeReason::CheckpointUnreadable
            } else {
                WorkspaceFileRewindUnsafeReason::FileReadFailed
            },
            tool_names: Vec::new(),
        }]));
    };

    let events = event_store.get_events(&session_id)?;
    // The original passes only the checkpoint and message targets here (file-rewind.ts lines
    // 311 to 315): `targetTurnId` never reaches the resolver from the plan.
    let checkpoints = resolve_target_checkpoints(
        &events,
        &PlanTarget {
            abort_signal: target.abort_signal,
            target_checkpoint_id: target.target_checkpoint_id,
            target_message_id: target.target_message_id,
            target_message_ids: target.target_message_ids,
            target_turn_id: None,
        },
    )?;
    if checkpoints.is_empty() {
        return Ok(empty_plan(Vec::new()));
    }

    let never = CancelToken::new();
    let mut artifacts: Vec<(WorkspaceCheckpointArtifact, CheckpointCreatedPayload)> = Vec::new();
    let mut unreadable_files: Vec<WorkspaceFileRewindUnsafeFile> = Vec::new();
    for checkpoint in checkpoints {
        throw_if_turn_aborted(target.abort_signal).map_err(|error| RuntimeError::from(*error))?;
        let read = (|| -> Result<WorkspaceCheckpointArtifact, RuntimeError> {
            let read = artifact_store.read_tool_result_artifact(
                &ToolArtifactReadRequest {
                    uri: checkpoint.snapshot_ref.clone(),
                    trace: Some(trace_context.clone()),
                },
                target.abort_signal.unwrap_or(&never),
            )?;
            let value: serde_json::Value = serde_json::from_str(&read.content)
                .map_err(|error| RuntimeError::named("SyntaxError", error.to_string()))?;
            parse_workspace_checkpoint_artifact(&value).map_err(contracts_error)
        })();
        match read {
            Ok(artifact) => artifacts.push((artifact, checkpoint)),
            Err(error) => unreadable_files.push(WorkspaceFileRewindUnsafeFile {
                current_hash: None,
                expected_hash: None,
                message: Some(error.to_string()),
                operation_count: checkpoint.file_count.unwrap_or(1).max(1) as u64,
                path: format!("checkpoint:{}", checkpoint.checkpoint_id),
                reason: WorkspaceFileRewindUnsafeReason::CheckpointUnreadable,
                tool_names: Vec::new(),
            }),
        }
    }

    let mut ignored_by_path: OrderedMap<IgnoredFileAggregate> = OrderedMap::default();
    let mut operations: Vec<FileCheckpointOperation> = Vec::new();
    let mut unsupported_by_path: OrderedMap<FileAggregate> = OrderedMap::default();

    for (artifact, checkpoint) in &artifacts {
        if is_ignored_shell_tool(&artifact.tool_name) {
            for file in &artifact.files {
                add_ignored_file(
                    &mut ignored_by_path,
                    &resolve_checkpoint_file_path(&workspace_root, &file.path),
                    &artifact.tool_name,
                );
            }
            continue;
        }

        for file in &artifact.files {
            // Write/ApplyPatch checkpoints keep the model's workspace-relative path while the
            // FileSystemPort takes absolute paths only: resolved here against the runtime's
            // workspace root, or safe files would be reported as file_read_failed.
            let file_path = resolve_checkpoint_file_path(&workspace_root, &file.path);
            let action = action_of(file.existed_before, file.before_content.as_ref());
            let after_content = match checkpoint_after_state(file) {
                CheckpointAfterState::Content(text) => Some(text),
                // Both are `undefined` in the original's resolver: a file that neither existed
                // nor got a hunk, and a patch that does not apply.
                CheckpointAfterState::Absent | CheckpointAfterState::Unknown => {
                    mark_unsafe(
                        &mut unsupported_by_path,
                        MarkUnsafe {
                            action,
                            current_hash: None,
                            expected_hash: None,
                            message: None,
                            path: &file_path,
                            reason: WorkspaceFileRewindUnsafeReason::UnsupportedCheckpoint,
                            tool_name: &artifact.tool_name,
                        },
                    );
                    continue;
                }
            };
            operations.push(FileCheckpointOperation {
                action,
                after_content,
                before_content: file.before_content.clone(),
                checkpoint: checkpoint.clone(),
                path: file_path,
                tool_name: artifact.tool_name.clone(),
            });
        }
    }

    let mut simulated_by_path: HashMap<String, PlannedFileState> = HashMap::new();
    let mut safe_by_path: OrderedMap<FileAggregate> = OrderedMap::default();
    let mut unsafe_by_path = unsupported_by_path;
    let mut apply_operations: Vec<FileCheckpointOperation> = Vec::new();

    for operation in operations.iter().rev() {
        throw_if_turn_aborted(target.abort_signal).map_err(|error| RuntimeError::from(*error))?;
        if !safe_by_path.contains(&operation.path) {
            safe_by_path.set(
                &operation.path,
                FileAggregate {
                    action: operation.action,
                    operation_count: 0,
                    path: operation.path.clone(),
                    tool_names: BTreeSet::new(),
                    unsafe_: None,
                },
            );
        }
        if let Some(aggregate) = safe_by_path.get_mut(&operation.path) {
            aggregate.operation_count += 1;
            aggregate.tool_names.insert(operation.tool_name.clone());
            aggregate.action = operation.action;
        }

        if unsafe_by_path.contains(&operation.path) {
            continue;
        }

        let current_state = match simulated_by_path.get(&operation.path) {
            Some(state) => Ok(state.clone()),
            None => read_current_file_state(
                runtime,
                &operation.path,
                trace_context,
                target.abort_signal,
            ),
        };
        let current_state = match current_state {
            Ok(state) => state,
            Err(failure) => {
                mark_unsafe(
                    &mut unsafe_by_path,
                    MarkUnsafe {
                        action: operation.action,
                        current_hash: None,
                        expected_hash: None,
                        message: Some(failure.message),
                        path: &operation.path,
                        reason: WorkspaceFileRewindUnsafeReason::FileReadFailed,
                        tool_name: &operation.tool_name,
                    },
                );
                continue;
            }
        };

        let expected_hash = hash_content(operation.after_content.as_deref());
        if current_state.hash != expected_hash {
            mark_unsafe(
                &mut unsafe_by_path,
                MarkUnsafe {
                    action: operation.action,
                    current_hash: Some(current_state.hash),
                    expected_hash: Some(expected_hash),
                    message: None,
                    path: &operation.path,
                    reason: WorkspaceFileRewindUnsafeReason::ExternalModified,
                    tool_name: &operation.tool_name,
                },
            );
            continue;
        }

        simulated_by_path.insert(
            operation.path.clone(),
            PlannedFileState {
                content: operation.before_content.clone(),
                exists: operation.before_content.is_some(),
                hash: hash_content(operation.before_content.as_deref()),
            },
        );
        apply_operations.push(operation.clone());
    }

    for path in unsafe_by_path.keys.clone() {
        safe_by_path.delete(&path);
        let count = operations
            .iter()
            .filter(|operation| operation.path == path)
            .count() as u64;
        if let Some(aggregate) = unsafe_by_path.get_mut(&path) {
            aggregate.operation_count = aggregate.operation_count.max(count);
        }
    }

    let mut safe_files: Vec<WorkspaceFileRewindSafeFile> = safe_by_path
        .into_values()
        .into_iter()
        .map(to_safe_file)
        .collect();
    safe_files.sort_by(|left, right| locale_compare_path(&left.path, &right.path));
    let mut unsafe_files = unreadable_files;
    unsafe_files.extend(unsafe_by_path.into_values().into_iter().map(to_unsafe_file));
    unsafe_files.sort_by(|left, right| locale_compare_path(&left.path, &right.path));
    let mut ignored_files: Vec<WorkspaceFileRewindIgnoredFile> = ignored_by_path
        .into_values()
        .into_iter()
        .map(to_ignored_file)
        .collect();
    ignored_files.sort_by(|left, right| locale_compare_path(&left.path, &right.path));

    let no_unsafe = unsafe_files.is_empty();
    Ok(WorkspaceFileRewindPlan {
        preview: WorkspaceFileRewindPreview {
            can_apply: !safe_files.is_empty() && no_unsafe,
            ignored_files,
            safe_files,
            unsafe_files,
        },
        operations: if no_unsafe {
            apply_operations
        } else {
            Vec::new()
        },
    })
}

/// `resolveCheckpointFilePath(workspaceRoot, path)`.
fn resolve_checkpoint_file_path(workspace_root: &str, path: &str) -> String {
    if path.starts_with('/') {
        path.to_string()
    } else {
        resolve_path(&[workspace_root, path])
    }
}

/// `resolveTargetCheckpoints(events, target)`.
fn resolve_target_checkpoints(
    events: &[SessionEvent],
    target: &PlanTarget<'_>,
) -> Result<Vec<CheckpointCreatedPayload>, RuntimeError> {
    let target_message_ids: Vec<MessageId> = match target.target_message_ids {
        Some(ids) if !ids.is_empty() => ids.to_vec(),
        _ => target
            .target_message_id
            .filter(|id| !id.is_empty())
            .map(|id| vec![id.clone()])
            .unwrap_or_default(),
    };
    let turn_id = target.target_turn_id.filter(|id| !id.is_empty());
    if !target_message_ids.is_empty() {
        let checkpoints = select_checkpoints_for_messages(events, &target_message_ids)?;
        if !checkpoints.is_empty() || turn_id.is_none() {
            return Ok(checkpoints);
        }
    }

    if let Some(turn_id) = turn_id.filter(|id| !id.contains('~')) {
        // An old TurnStarted has no user messageId, so rowId->messageId cannot find the
        // workspace checkpoint; a regular turn falls back to the event's turnId exactly. A split
        // product turn carries a "~q" suffix and must not fall back to the runtime turn id.
        return Ok(events
            .iter()
            .filter(|event| event.type_ == SessionEventType::CheckpointCreated)
            .filter(|event| event.turn_id.as_deref().unwrap_or("") == turn_id)
            .filter_map(|event| {
                serde_json::from_value::<CheckpointCreatedPayload>(event.payload.clone()).ok()
            })
            .filter(|checkpoint| {
                checkpoint.scope == RewindScope::Workspace || checkpoint.scope == RewindScope::Both
            })
            .collect());
    }

    Ok(
        select_checkpoint_for_rewind(events, target.target_checkpoint_id)?
            .into_iter()
            .collect(),
    )
}

/// `readCurrentFileState(path, traceContext, abortSignal)`.
fn read_current_file_state(
    runtime: &AgentRuntime,
    path: &str,
    trace_context: &TraceContext,
    abort_signal: Option<&CancelToken>,
) -> Result<PlannedFileState, FileReadFailure> {
    let Some(file_system_port) = runtime.lock().file_system_port.clone() else {
        return Err(FileReadFailure {
            message: "Cannot read properties of undefined (reading 'readTextFile')".to_string(),
        });
    };
    let never = CancelToken::new();
    match file_system_port.read_text_file(
        &FileSystemReadTextRequest {
            path: path.to_string(),
            encoding: None,
            max_bytes: None,
            trace: Some(trace_context.clone()),
        },
        &FileSystemOperationOptions::default(),
        abort_signal.unwrap_or(&never),
    ) {
        Ok(read) => Ok(PlannedFileState {
            hash: hash_content(Some(&read.content)),
            content: Some(read.content),
            exists: true,
        }),
        Err(error) if error.code == FileSystemErrorCode::NotFound => Ok(PlannedFileState {
            content: None,
            exists: false,
            hash: hash_content(None),
        }),
        Err(error) => Err(FileReadFailure {
            message: error.message,
        }),
    }
}

/// `hashContent(content)`: `"missing"` for no file, else the SHA-256 hex of the UTF-8 text.
fn hash_content(content: Option<&str>) -> String {
    match content {
        None => "missing".to_string(),
        Some(text) => sha256_hex(text.as_bytes()),
    }
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 (FIPS 180-4) as lowercase hex; streamed over 64-byte blocks, the padding built in
/// a two-block tail so the input is never copied.
fn sha256_hex(bytes: &[u8]) -> String {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut compress = |block: &[u8; 64]| {
        let mut w = [0u32; 64];
        for (index, word) in block.as_chunks::<4>().0.iter().enumerate() {
            w[index] = u32::from_be_bytes(*word);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choose = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(choose)
                .wrapping_add(SHA256_K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    };
    let (blocks, rest) = bytes.as_chunks::<64>();
    for block in blocks {
        compress(block);
    }
    let mut tail = [0u8; 128];
    tail[..rest.len()].copy_from_slice(rest);
    tail[rest.len()] = 0x80;
    let tail_len = if rest.len() < 56 { 64 } else { 128 };
    let bit_length = (bytes.len() as u64).wrapping_mul(8);
    tail[tail_len - 8..tail_len].copy_from_slice(&bit_length.to_be_bytes());
    for block in tail[..tail_len].as_chunks::<64>().0 {
        compress(block);
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for word in state {
        for byte in word.to_be_bytes() {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 15) as usize] as char);
        }
    }
    out
}

/// `isIgnoredShellTool(toolName)`.
fn is_ignored_shell_tool(tool_name: &str) -> bool {
    let normalized: String = tool_name
        .to_lowercase()
        .chars()
        .filter(|char| char.is_ascii_lowercase() || char.is_ascii_digit())
        .collect();
    normalized == "bash"
        || normalized == "shell"
        || normalized.contains("terminal")
        || normalized.ends_with("shell")
}

/// The input of `markUnsafe`.
struct MarkUnsafe<'a> {
    action: WorkspaceFileRewindAction,
    current_hash: Option<String>,
    expected_hash: Option<String>,
    message: Option<String>,
    path: &'a str,
    reason: WorkspaceFileRewindUnsafeReason,
    tool_name: &'a str,
}

/// `markUnsafe(aggregates, input)`: the first reason stays; hashes and message take the
/// newest defined value.
fn mark_unsafe(aggregates: &mut OrderedMap<FileAggregate>, input: MarkUnsafe<'_>) {
    if let Some(existing) = aggregates.get_mut(input.path) {
        existing.operation_count += 1;
        existing.tool_names.insert(input.tool_name.to_string());
        let previous = existing.unsafe_.take().unwrap_or_default();
        existing.unsafe_ = Some(UnsafeDetail {
            current_hash: input.current_hash.or(previous.current_hash),
            expected_hash: input.expected_hash.or(previous.expected_hash),
            message: input.message.or(previous.message),
            reason: previous.reason.or(Some(input.reason)),
        });
        return;
    }
    aggregates.set(
        input.path,
        FileAggregate {
            action: input.action,
            operation_count: 1,
            path: input.path.to_string(),
            tool_names: BTreeSet::from([input.tool_name.to_string()]),
            unsafe_: Some(UnsafeDetail {
                current_hash: input.current_hash,
                expected_hash: input.expected_hash,
                message: input.message,
                reason: Some(input.reason),
            }),
        },
    );
}

/// `addIgnoredFile(aggregates, path, toolName)`.
fn add_ignored_file(
    aggregates: &mut OrderedMap<IgnoredFileAggregate>,
    path: &str,
    tool_name: &str,
) {
    if let Some(existing) = aggregates.get_mut(path) {
        existing.operation_count += 1;
        existing.tool_names.insert(tool_name.to_string());
        return;
    }
    aggregates.set(
        path,
        IgnoredFileAggregate {
            operation_count: 1,
            path: path.to_string(),
            tool_names: BTreeSet::from([tool_name.to_string()]),
        },
    );
}

/// `toSafeFile(file)`. `Array.prototype.sort()` compares UTF-16 code units; a `BTreeSet` of
/// `String` orders by bytes, the same order for every name below U+10000 that is not a
/// surrogate-range comparison (tool names are ASCII).
fn to_safe_file(file: FileAggregate) -> WorkspaceFileRewindSafeFile {
    WorkspaceFileRewindSafeFile {
        action: file.action,
        operation_count: file.operation_count,
        path: file.path,
        tool_names: file.tool_names.into_iter().collect(),
    }
}

/// `toUnsafeFile(file)`: empty strings drop out, as the original's truthiness spreads do.
fn to_unsafe_file(file: FileAggregate) -> WorkspaceFileRewindUnsafeFile {
    let detail = file.unsafe_.unwrap_or_default();
    let non_empty = |value: Option<String>| value.filter(|text| !text.is_empty());
    WorkspaceFileRewindUnsafeFile {
        current_hash: non_empty(detail.current_hash),
        expected_hash: non_empty(detail.expected_hash),
        message: non_empty(detail.message),
        operation_count: file.operation_count,
        path: file.path,
        reason: detail
            .reason
            .unwrap_or(WorkspaceFileRewindUnsafeReason::UnsupportedCheckpoint),
        tool_names: file.tool_names.into_iter().collect(),
    }
}

/// `toIgnoredFile(file)`.
fn to_ignored_file(file: IgnoredFileAggregate) -> WorkspaceFileRewindIgnoredFile {
    WorkspaceFileRewindIgnoredFile {
        operation_count: file.operation_count,
        path: file.path,
        reason: WorkspaceFileRewindIgnoredReason::BashIgnored,
        tool_names: file.tool_names.into_iter().collect(),
    }
}

/// The ICU root primary order of the ASCII punctuation and symbols (non-ignorable, as V8's
/// `localeCompare` without options): `_ - , ; : ! ? . ' " ( ) [ ] { } @ * / \ & # % ` ^ + < = >
/// | ~ $`, then digits, then letters. Index = rank; 0 marks a character outside the table.
const PUNCTUATION_ORDER: &[u8] = b" _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// One character's collation key: (primary class and weight, tertiary case bit).
fn collation_key(char: char) -> (u32, u32) {
    if let Some(rank) = PUNCTUATION_ORDER
        .iter()
        .position(|byte| *byte as char == char)
    {
        return (rank as u32 + 1, 0);
    }
    let base = PUNCTUATION_ORDER.len() as u32 + 1;
    if char.is_ascii_digit() {
        return (base + (char as u32 - '0' as u32), 0);
    }
    if char.is_ascii_alphabetic() {
        let lower = char.to_ascii_lowercase() as u32 - 'a' as u32;
        return (base + 10 + lower, u32::from(char.is_ascii_uppercase()));
    }
    // Outside ASCII: after every ASCII letter, by code point (a fallback, not ICU order).
    (base + 36 + char as u32, 0)
}

/// `left.localeCompare(right)` for paths: primary weights first, then lower case before upper
/// case from left to right.
fn locale_compare_path(left: &str, right: &str) -> Ordering {
    left.chars()
        .map(|char| collation_key(char).0)
        .cmp(right.chars().map(|char| collation_key(char).0))
        .then_with(|| {
            left.chars()
                .map(|char| collation_key(char).1)
                .cmp(right.chars().map(|char| collation_key(char).1))
        })
}

#[cfg(test)]
mod tests {
    //! Expected values from `lanes/t13/fork_rewind_probe.ts`, which runs the original's
    //! `previewWorkspaceFileRewind` over in-memory doubles of the same shape.

    use std::collections::HashMap;
    use std::sync::Arc;

    use serde_json::{Value, json};
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::interfaces::file_system_port::*;
    use zc_contracts::interfaces::session_port::PortError;
    use zc_contracts::interfaces::tool_artifact_store_port::{
        ToolArtifactReadRequest, ToolArtifactReadResult, ToolArtifactStorePort,
        ToolArtifactWriteRequest, ToolArtifactWriteResult,
    };
    use zc_rt::CancelToken;

    use super::*;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::agent_runtime::test_support::{
        test_deps, test_runtime_with, test_session_id,
    };
    use crate::runtime::types::AgentRuntimeConfig;

    struct Files(HashMap<String, String>);

    fn failure(code: FileSystemErrorCode, message: &str) -> FileSystemPortError {
        create_file_system_error(FileSystemErrorDetails {
            code,
            path: None,
            message: message.to_string(),
            cause: None,
        })
    }

    macro_rules! unused {
        ($name:ident, $request:ty, $result:ty) => {
            fn $name(
                &self,
                _request: &$request,
                _options: &FileSystemOperationOptions,
                _cancel: &CancelToken,
            ) -> Result<$result, FileSystemPortError> {
                Err(failure(FileSystemErrorCode::InvalidPath, "unused"))
            }
        };
    }

    impl FileSystemPort for Files {
        unused!(
            create_directory,
            FileSystemCreateDirectoryRequest,
            FileSystemCreateDirectoryResult
        );
        unused!(stat, FileSystemStatRequest, FileSystemStatResult);
        unused!(
            read_binary_file,
            FileSystemReadBytesRequest,
            FileSystemReadBytesResult
        );
        unused!(
            read_text_file_range,
            FileSystemReadTextRangeRequest,
            FileSystemReadTextRangeResult
        );
        unused!(
            write_text_file,
            FileSystemWriteTextRequest,
            FileSystemWriteTextResult
        );
        unused!(
            remove_file,
            FileSystemRemoveFileRequest,
            FileSystemRemoveFileResult
        );
        unused!(
            list_directory,
            FileSystemListDirectoryRequest,
            FileSystemListDirectoryResult
        );
        unused!(
            search_files,
            FileSystemSearchFilesRequest,
            FileSystemSearchFilesResult
        );
        unused!(
            search_text,
            FileSystemSearchTextRequest,
            FileSystemSearchTextResult
        );

        fn read_text_file(
            &self,
            request: &FileSystemReadTextRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemReadTextResult, FileSystemPortError> {
            let Some(content) = self.0.get(&request.path) else {
                return Err(failure(FileSystemErrorCode::NotFound, "missing"));
            };
            Ok(FileSystemReadTextResult {
                path: request.path.clone(),
                content: content.clone(),
                encoding: FileSystemTextEncoding::Utf8,
                line_endings: None,
                bytes_read: 1,
                size_bytes: 1,
                truncated: false,
                revision: None,
            })
        }
    }

    struct Artifacts(HashMap<String, String>);

    impl ToolArtifactStorePort for Artifacts {
        fn write_tool_result_artifact(
            &self,
            _request: &ToolArtifactWriteRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactWriteResult, PortError> {
            Err(PortError::failed("unused"))
        }
        fn read_tool_result_artifact(
            &self,
            request: &ToolArtifactReadRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactReadResult, PortError> {
            let content = self.0.get(&request.uri).cloned().unwrap_or_default();
            Ok(ToolArtifactReadResult {
                uri: request.uri.clone(),
                bytes: content.len() as i64,
                content,
                content_type: "application/json".to_string(),
                path: None,
            })
        }
    }

    fn artifact(tool_name: &str, files: Value) -> String {
        json!({
            "version": 1,
            "kind": "workspace_file_before_change",
            "createdAt": "2026-01-01T00:00:00.000Z",
            "toolCallId": "c",
            "toolName": tool_name,
            "files": files,
        })
        .to_string()
    }

    fn runtime(with_artifacts: bool, with_files: bool) -> Arc<AgentRuntime> {
        let mut deps = test_deps();
        if with_files {
            deps.file_system_port = Some(Arc::new(Files(HashMap::from([
                ("/w/a.txt".to_string(), "after-a".to_string()),
                ("/w/b.txt".to_string(), "changed-b".to_string()),
            ]))));
        }
        if with_artifacts {
            deps.artifact_store = Some(Arc::new(Artifacts(HashMap::from([
                (
                    "art://1".to_string(),
                    artifact(
                        "Write",
                        json!([
                            { "path": "a.txt", "existedBefore": true, "beforeContent": "before-a",
                              "afterContent": "after-a", "structuredPatch": [] },
                            { "path": "/w/b.txt", "existedBefore": false, "beforeContent": null,
                              "afterContent": "after-b", "structuredPatch": [] },
                            { "path": "c.txt", "existedBefore": false, "beforeContent": null,
                              "structuredPatch": [] },
                        ]),
                    ),
                ),
                (
                    "art://2".to_string(),
                    artifact(
                        "Bash",
                        json!([{ "path": "z.txt", "existedBefore": true, "beforeContent": "q",
                                 "afterContent": "r", "structuredPatch": [] }]),
                    ),
                ),
            ]))));
        }
        let runtime = test_runtime_with(AgentRuntimeConfig::default(), deps);
        runtime.lock().workspace_root = "/w".to_string();
        let event_store = runtime.lock().event_store.clone();
        for n in 1..=2 {
            event_store
                .append(SessionEvent {
                    id: format!("ev{n}"),
                    session_id: test_session_id(),
                    turn_id: Some("T1".to_string()),
                    type_: SessionEventType::CheckpointCreated,
                    timestamp: n,
                    trace_id: "t".to_string(),
                    sequence_number: n,
                    payload: json!({
                        "checkpointId": format!("cp{n}"),
                        "messageId": "m1",
                        "scope": "workspace",
                        "snapshotRef": format!("art://{n}"),
                        "fileCount": 1,
                    }),
                })
                .expect("the event is stored");
        }
        runtime
    }

    fn preview(runtime: &AgentRuntime, options: PreviewWorkspaceFileRewindOptions) -> Value {
        serde_json::to_value(
            preview_workspace_file_rewind(runtime, Some(options)).expect("the preview is built"),
        )
        .expect("serializes")
    }

    #[test]
    fn preview_by_message_matches_the_original() {
        let runtime = runtime(true, true);
        let got = preview(
            &runtime,
            PreviewWorkspaceFileRewindOptions {
                target_message_id: Some("m1".to_string()),
                ..Default::default()
            },
        );
        assert_eq!(
            got,
            json!({
                "canApply": false,
                "ignoredFiles": [{ "operationCount": 1, "path": "/w/z.txt",
                                   "reason": "bash_ignored", "toolNames": ["Bash"] }],
                "safeFiles": [{ "action": "restore", "operationCount": 1, "path": "/w/a.txt",
                                "toolNames": ["Write"] }],
                "unsafeFiles": [
                    { "operationCount": 1, "path": "/w/b.txt", "reason": "external_modified",
                      "toolNames": ["Write"],
                      "expectedHash": "46363ccb61523cac83fd0186ab3cffb1439089681051fcb48af974f8eaef0859",
                      "currentHash": "8bb6a9275a96498650c159f170bde2ebd1e8b4518bc2c197d0c3a1c49f781397" },
                    { "operationCount": 1, "path": "/w/c.txt",
                      "reason": "unsupported_checkpoint", "toolNames": ["Write"] },
                ],
            })
        );
    }

    #[test]
    fn a_turn_target_alone_falls_to_the_latest_checkpoint_as_in_the_original() {
        let runtime = runtime(true, true);
        let expected = json!({
            "canApply": false,
            "ignoredFiles": [{ "operationCount": 1, "path": "/w/z.txt",
                               "reason": "bash_ignored", "toolNames": ["Bash"] }],
            "safeFiles": [],
            "unsafeFiles": [],
        });
        for turn in ["T1", "T1~q2"] {
            let got = preview(
                &runtime,
                PreviewWorkspaceFileRewindOptions {
                    target_turn_id: Some(turn.to_string()),
                    ..Default::default()
                },
            );
            assert_eq!(got, expected, "turn {turn}");
        }
    }

    #[test]
    fn missing_ports_answer_as_the_original() {
        let no_store = preview(&runtime(false, true), Default::default());
        assert_eq!(
            no_store,
            json!({ "canApply": false, "ignoredFiles": [], "safeFiles": [], "unsafeFiles": [{
                "operationCount": 1, "path": "workspace", "reason": "checkpoint_unreadable",
                "toolNames": [], "message": "ArtifactStore is not configured." }] })
        );
        let no_fs = preview(&runtime(true, false), Default::default());
        assert_eq!(
            no_fs,
            json!({ "canApply": false, "ignoredFiles": [], "safeFiles": [], "unsafeFiles": [{
                "operationCount": 1, "path": "workspace", "reason": "file_read_failed",
                "toolNames": [], "message": "FileSystemPort is not configured." }] })
        );
    }

    #[test]
    fn sha256_and_path_order_match_node() {
        let inputs = [
            String::new(),
            "abc".to_string(),
            "x".repeat(55),
            "x".repeat(56),
            "x".repeat(64),
            "\u{e9}t\u{e9}".to_string(),
        ];
        let expected = [
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "d5e285683cd4efc02d021a5c62014694958901005d6f71e89e0989fac77e4072",
            "04c26261370ee7541549d16dee320c723e3fd14671e66a099afe0a377c16888e",
            "7ce100971f64e7001e8fe5a51973ecdfe1ced42befe7ee8d5fd6219506b5393c",
            "bd010c64132bf5cae8aea89f6762515727dcf68a5dd1de813c87f50a16c4513c",
        ];
        for (input, expected) in inputs.iter().zip(expected) {
            assert_eq!(hash_content(Some(input)), expected);
        }
        assert_eq!(hash_content(None), "missing");
        let mut paths = vec![
            "b.txt", "B.txt", "a_b", "a-b", "a.b", "a/b", "a1", "A1", "a", "_x", "~x", "$x", "10",
            "9",
        ];
        paths.sort_by(|left, right| locale_compare_path(left, right));
        assert_eq!(
            paths,
            [
                "_x", "~x", "$x", "10", "9", "a", "a_b", "a-b", "a.b", "a/b", "a1", "A1", "b.txt",
                "B.txt"
            ]
        );
    }

    #[test]
    fn shell_tools_are_ignored_by_their_normalized_name() {
        for (name, ignored) in [
            ("Bash", true),
            ("shell", true),
            ("run_terminal_cmd", true),
            ("PowerShell", true),
            ("Write", false),
            ("Edit", false),
        ] {
            assert_eq!(is_ignored_shell_tool(name), ignored, "{name}");
        }
    }
}
