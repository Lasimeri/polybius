//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/workspace-fork.ts` (297 lines):
//! `restoreWorkspaceCheckpointFiles`, the restore that `/rewind <checkpoint>` and `/fork
//! <checkpoint>` share (pinned by lanes/t2/checkpoint_probe.ts run 1796137418613: a file that
//! did not exist before is removed, any other gets its old content back, written atomically
//! with its parents created).
//!
//! DEVIATION (coordinator's decision D9.3): before a file is written or removed, its state on
//! disk must be the one the checkpoint left (`checkpoint_after_state`, from file-rewind.ts
//! `resolveCheckpointAfterContent`; the original compares content hashes, `hashContent`, which
//! for equal texts is the same test: zc-core has no SHA-256 in its dependency set, so the texts
//! are compared). A file that changed after the checkpoint, or whose expected state cannot be
//! worked out, is refused and left as it is. The original restores without this check.
//!
//! Not ported: `forkWorkspaceAtMessage` (fork at a message, reached only by the protocol
//! server's edit-and-retry, not by the TUI's `/fork <checkpoint>`); the fork itself is the
//! store's (polybius `chat_store.rs`, it needs the session store).

use std::path::Path;

use zc_contracts::rewind::index::WorkspaceCheckpointFile;
use zc_libs::diff::{Hunk, Patch, apply_patch};

use crate::runtime::helpers::rewind::RestoredFileLine;

/// The state a checkpoint left its file in (what the tool wrote).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckpointAfterState {
    /// The file holds exactly this text.
    Content(String),
    /// The tool created nothing: the file is absent.
    Absent,
    /// It cannot be worked out (a patch that does not fit its old content).
    Unknown,
}

/// `resolveCheckpointAfterContent` (file-rewind.ts): the saved `afterContent` (Write), else the
/// old content with the saved hunks applied (`applyPatch`, fuzz 0, line endings kept: Edit);
/// "absent" for a file that neither existed nor got a hunk.
pub fn checkpoint_after_state(file: &WorkspaceCheckpointFile) -> CheckpointAfterState {
    if let Some(after) = &file.after_content {
        return CheckpointAfterState::Content(after.clone());
    }
    if !file.existed_before && file.before_content.is_none() && file.structured_patch.is_empty() {
        return CheckpointAfterState::Absent;
    }
    let patch = Patch {
        old_file_name: Some(file.path.clone()),
        new_file_name: Some(file.path.clone()),
        old_header: None,
        new_header: None,
        hunks: file
            .structured_patch
            .iter()
            .map(|hunk| Hunk {
                old_start: hunk.old_start as usize,
                old_lines: hunk.old_lines as usize,
                new_start: hunk.new_start as usize,
                new_lines: hunk.new_lines as usize,
                lines: hunk.lines.clone(),
            })
            .collect(),
        ..Patch::default()
    };
    match apply_patch(file.before_content.as_deref().unwrap_or(""), &patch) {
        Some(after) => CheckpointAfterState::Content(after),
        None => CheckpointAfterState::Unknown,
    }
}

/// The file's text now, `None` when it does not exist; `Err` when it cannot be read.
fn current_content(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "not UTF-8 text".to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Whether the file is still what the checkpoint left (D9.3).
pub fn matches_checkpoint(file: &WorkspaceCheckpointFile) -> bool {
    let Ok(now) = current_content(Path::new(&file.path)) else {
        return false;
    };
    match (checkpoint_after_state(file), now) {
        (CheckpointAfterState::Content(after), Some(now)) => after == now,
        (CheckpointAfterState::Absent, None) => true,
        _ => false,
    }
}

/// `writeTextFile({ atomic: true, createParents: true })`: a sibling temporary file renamed
/// over the target.
fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = path.with_file_name(format!(".{name}.{}.tmp", zc_libs::ids::uuid_v4()));
    std::fs::write(&temporary, content)?;
    std::fs::rename(&temporary, path)
}

/// `restoreWorkspaceCheckpointFiles` with the D9.3 check: per file `restore <path>` (old
/// content written back), `delete <path>` (removed, missing is fine) or `refuse <path>` (it
/// changed after the checkpoint; nothing done). An I/O failure of a write or removal is an
/// error, as the original's file-system port throws.
pub fn restore_workspace_checkpoint_files(
    files: &[WorkspaceCheckpointFile],
) -> Result<Vec<RestoredFileLine>, String> {
    let mut lines = Vec::new();
    for file in files {
        let path = Path::new(&file.path);
        if !matches_checkpoint(file) {
            lines.push(RestoredFileLine {
                action: "refuse",
                path: file.path.clone(),
            });
            continue;
        }
        match (&file.before_content, file.existed_before) {
            (Some(before), true) => {
                write_atomic(path, before).map_err(|error| error.to_string())?;
                lines.push(RestoredFileLine {
                    action: "restore",
                    path: file.path.clone(),
                });
            }
            _ => {
                match std::fs::remove_file(path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.to_string()),
                }
                lines.push(RestoredFileLine {
                    action: "delete",
                    path: file.path.clone(),
                });
            }
        }
    }
    Ok(lines)
}

/// The original's runtime functions of this file (lane t13). `restoreWorkspaceCheckpointFiles`
/// over the runtime's `FileSystemPort`, one to one: no D9.3 check (that check belongs to the
/// screen's restore above, which writes through `std::fs`; the two do not share a core because
/// their I/O and their contract differ).
pub mod on_runtime {
    use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
    use zc_contracts::interfaces::file_system_port::{
        FileSystemOperationOptions, FileSystemPortError, FileSystemRemoveFileRequest,
        FileSystemWriteTextRequest,
    };
    use zc_contracts::rewind::index::WorkspaceCheckpointFile;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::CancelToken;

    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::helpers::turn_errors::throw_if_turn_aborted;
    use crate::runtime::types::{
        RuntimeError, ThrownError, WorkspaceFileRewindAction, WorkspaceForkResult,
        WorkspaceRewindRestoredFile,
    };
    use serde_json::{Value, json};
    use zc_contracts::events::session_events::SessionEventType;
    use zc_contracts::interfaces::shared::{MessageId, SessionId};
    use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactReadRequest;
    use zc_contracts::rewind::index::{
        RewindStrategy, WorkspaceCheckpointArtifact, parse_workspace_checkpoint_artifact,
    };

    use crate::runtime::helpers::rewind::rewind_on_runtime::{
        contracts_error, format_workspace_fork_at_message_notice_body,
        select_checkpoints_for_messages,
    };
    use crate::runtime::internal_turn_methods::CopySessionMessagesForForkOptions;
    use crate::runtime::methods::events::{append_event, create_event};
    use crate::runtime::methods::session_fork::{
        ForkBoundary, build_fork_history_messages, copy_goal_state_for_fork, create_forked_session,
        fork_conversation_from_message, fork_source_messages_for_session, persist_fork_boundary,
        resolve_fork_history_end_index,
    };
    use crate::runtime::methods::workspace_checkpoints::copy_session_messages_for_fork;

    /// A thrown `FileSystemPortError` as the runtime's error value.
    pub fn file_system_error(error: FileSystemPortError) -> RuntimeError {
        RuntimeError::Thrown(ThrownError {
            name: FileSystemPortError::NAME.to_string(),
            message: error.message,
            code: serde_json::to_value(error.code)
                .ok()
                .and_then(|code| code.as_str().map(str::to_string)),
            ..ThrownError::default()
        })
    }

    /// `restoreWorkspaceCheckpointFiles(runtime, files, traceContext, abortSignal?)`: a file
    /// that did not exist before (or has no old content) is removed (missing is fine), any
    /// other gets its old content back, written atomically with its parents created.
    pub fn restore_workspace_checkpoint_files(
        runtime: &AgentRuntime,
        files: &[WorkspaceCheckpointFile],
        trace_context: &TraceContext,
        abort_signal: Option<&CancelToken>,
    ) -> Result<Vec<WorkspaceRewindRestoredFile>, RuntimeError> {
        let Some(file_system_port) = runtime.lock().file_system_port.clone() else {
            return Err(RuntimeError::from(create_core_error(
                CoreErrorType::ConfigurationError,
                "FileSystemPort is not configured",
                Some(CreateCoreErrorOptions {
                    recoverable: Some(true),
                    ..CreateCoreErrorOptions::default()
                }),
            )));
        };
        let never = CancelToken::new();
        let cancel = abort_signal.unwrap_or(&never);
        let options = FileSystemOperationOptions::default();

        let mut restored_files = Vec::new();
        for file in files {
            throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;
            let before_content = match (&file.before_content, file.existed_before) {
                (Some(before_content), true) => before_content,
                _ => {
                    file_system_port
                        .remove_file(
                            &FileSystemRemoveFileRequest {
                                path: file.path.clone(),
                                missing_ok: Some(true),
                                trace: Some(trace_context.clone()),
                            },
                            &options,
                            cancel,
                        )
                        .map_err(file_system_error)?;
                    restored_files.push(WorkspaceRewindRestoredFile {
                        action: WorkspaceFileRewindAction::Delete,
                        bytes_written: None,
                        path: file.path.clone(),
                    });
                    continue;
                }
            };

            let write = file_system_port
                .write_text_file(
                    &FileSystemWriteTextRequest {
                        path: file.path.clone(),
                        content: before_content.clone(),
                        encoding: None,
                        line_endings: None,
                        create_parents: Some(true),
                        atomic: Some(true),
                        expected_revision: None,
                        trace: Some(trace_context.clone()),
                    },
                    &options,
                    cancel,
                )
                .map_err(file_system_error)?;
            restored_files.push(WorkspaceRewindRestoredFile {
                action: WorkspaceFileRewindAction::Restore,
                bytes_written: u64::try_from(write.bytes_written).ok(),
                path: file.path.clone(),
            });
        }

        Ok(restored_files)
    }

    fn core_error(type_: CoreErrorType, message: &str, context: Value) -> RuntimeError {
        RuntimeError::from(create_core_error(
            type_,
            message,
            Some(CreateCoreErrorOptions {
                context: match context {
                    Value::Object(map) => Some(map),
                    _ => None,
                },
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        ))
    }

    /// `forkWorkspaceAtMessage({ abortSignal?, forkedSessionId?, targetMessageId,
    /// traceContext })`.
    pub fn fork_workspace_at_message(
        runtime: &AgentRuntime,
        abort_signal: Option<&CancelToken>,
        forked_session_id: Option<SessionId>,
        target_message_id: &MessageId,
        trace_context: &TraceContext,
    ) -> Result<WorkspaceForkResult, RuntimeError> {
        let (session_store, session_id, event_store) = {
            let internal = runtime.lock();
            (
                internal.session_store.clone(),
                internal.session_id.clone(),
                internal.event_store.clone(),
            )
        };
        let Some(session_store) = session_store else {
            return Err(core_error(
                CoreErrorType::ConfigurationError,
                "Fork requires a session adapter.",
                json!({ "hasSessionStore": false }),
            ));
        };

        let Some(parent_session) = session_store.get_session(&session_id)? else {
            return Err(core_error(
                CoreErrorType::SessionNotFound,
                &format!("Session not found: {session_id}"),
                json!({ "sessionId": session_id }),
            ));
        };

        let parent_messages = session_store.messages(&session_id)?;
        let fork_source_messages =
            fork_source_messages_for_session(&parent_messages, &parent_session);
        let Some(target_index) = fork_source_messages
            .iter()
            .position(|message| message.info.id() == target_message_id)
        else {
            return Err(core_error(
                CoreErrorType::InvalidStateTransition,
                &format!("Fork target message not found in session store: {target_message_id}"),
                json!({ "messageId": target_message_id }),
            ));
        };

        let fork_history_end_index =
            resolve_fork_history_end_index(&fork_source_messages, target_index, true);
        let session_events = event_store.get_events(&session_id)?;
        // Only the checkpoints after the fork point are undone. The target turn's own
        // checkpoint belongs to the copied history and its output stays; a checkpoint that hangs
        // on an assistant and a tool message at once counts as "before the fork point" when it
        // hits the history prefix.
        let history_message_ids: Vec<MessageId> = fork_source_messages[..fork_history_end_index]
            .iter()
            .map(|message| message.info.id().clone())
            .collect();
        let history_checkpoint_ids: Vec<String> =
            select_checkpoints_for_messages(&session_events, &history_message_ids)?
                .into_iter()
                .map(|checkpoint| checkpoint.checkpoint_id)
                .collect();
        let later_message_ids: Vec<MessageId> = fork_source_messages[fork_history_end_index..]
            .iter()
            .map(|message| message.info.id().clone())
            .collect();
        let later_checkpoints: Vec<_> =
            select_checkpoints_for_messages(&session_events, &later_message_ids)?
                .into_iter()
                .filter(|checkpoint| !history_checkpoint_ids.contains(&checkpoint.checkpoint_id))
                .collect();

        if later_checkpoints.is_empty() {
            // No file change after the fork point: the workspace already is at the fork point,
            // the same as a pure conversation fork that touches no file.
            return fork_conversation_from_message(
                runtime,
                forked_session_id,
                target_message_id,
                trace_context,
                false,
            );
        }

        let (artifact_store, has_file_system_port) = {
            let internal = runtime.lock();
            (
                internal.artifact_store.clone(),
                internal.file_system_port.is_some(),
            )
        };
        let (Some(artifact_store), true) = (artifact_store.clone(), has_file_system_port) else {
            return Err(core_error(
                CoreErrorType::ConfigurationError,
                "Fork requires session, artifact, and file-system adapters.",
                json!({
                    "hasArtifactStore": artifact_store.is_some(),
                    "hasFileSystemPort": has_file_system_port,
                    "hasSessionStore": true,
                }),
            ));
        };

        // Every snapshot is read before any side effect: one missing artifact fails the whole
        // fork, so files never stop half-written between the fork point and the current state.
        let never = CancelToken::new();
        let mut artifacts: Vec<WorkspaceCheckpointArtifact> = Vec::new();
        for checkpoint in &later_checkpoints {
            throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;
            let read = artifact_store.read_tool_result_artifact(
                &ToolArtifactReadRequest {
                    uri: checkpoint.snapshot_ref.clone(),
                    trace: Some(trace_context.clone()),
                },
                abort_signal.unwrap_or(&never),
            )?;
            let value: Value = serde_json::from_str(&read.content)
                .map_err(|error| RuntimeError::named("SyntaxError", error.to_string()))?;
            artifacts.push(parse_workspace_checkpoint_artifact(&value).map_err(contracts_error)?);
        }

        // A file at the fork point = the before state of its first change after the fork point;
        // with several changes of one file only the earliest record applies.
        let mut earliest_files: Vec<WorkspaceCheckpointFile> = Vec::new();
        for artifact in &artifacts {
            for file in &artifact.files {
                if !earliest_files.iter().any(|seen| seen.path == file.path) {
                    earliest_files.push(file.clone());
                }
            }
        }

        let forked_session_id =
            create_forked_session(runtime, &parent_session, forked_session_id, None)?;
        let fork_history_messages = build_fork_history_messages(
            &parent_messages,
            &fork_source_messages,
            target_index,
            fork_history_end_index,
        );
        let copied = copy_session_messages_for_fork(
            runtime,
            CopySessionMessagesForForkOptions {
                forked_session_id: forked_session_id.clone(),
                messages: fork_history_messages,
                trace_context: trace_context.clone(),
            },
        )?;
        copy_goal_state_for_fork(
            runtime,
            &forked_session_id,
            None,
            &copied.message_id_map,
            trace_context,
        )?;
        let restored_files = restore_workspace_checkpoint_files(
            runtime,
            &earliest_files,
            trace_context,
            abort_signal,
        )?;
        // The three fork paths write the same boundary: not only the synthetic notice but also
        // the session_fork timeline part.
        let copied_target_message_id = copied
            .message_id_map
            .iter()
            .find(|(from, _)| from == target_message_id)
            .map(|(_, to)| to.clone());
        persist_fork_boundary(
            runtime,
            ForkBoundary {
                forked_session_id: &forked_session_id,
                part_id: format!("fork_{session_id}_{target_message_id}_timeline"),
                copied_target_message_id,
                target_message_id,
                target_checkpoint_id: None,
                restored_file_count: restored_files.len(),
                notice_text: format_workspace_fork_at_message_notice_body(
                    &session_id,
                    &restored_files,
                    target_message_id,
                    later_checkpoints.len(),
                ),
                trace_context,
            },
        )?;

        let forked_event = create_event(
            runtime,
            SessionEventType::SessionForked,
            json!({
                "originalSessionId": session_id,
                "forkedSessionId": forked_session_id,
                "forkPoint": fork_history_end_index,
                "targetMessageId": target_message_id,
                "restoredFileCount": restored_files.len(),
                "strategy": RewindStrategy::ForkRequired,
            }),
            trace_context,
        );
        append_event(runtime, forked_event, trace_context)?;

        Ok(WorkspaceForkResult {
            checkpoint: None,
            copied_message_count: copied.copied_message_count as u64,
            response: format!(
                "Forked session {forked_session_id} from message {target_message_id}: copied {} messages and restored {} file{} to the fork point.",
                copied.copied_message_count,
                restored_files.len(),
                if restored_files.len() == 1 { "" } else { "s" }
            ),
            forked_session_id,
            parent_session_id: session_id,
            target_message_id: target_message_id.clone(),
            target_checkpoint_id: None,
            restored_files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(value: serde_json::Value) -> WorkspaceCheckpointFile {
        serde_json::from_value(value).expect("a checkpoint file")
    }

    /// The Edit artifact of lanes/t2/checkpoint_probe.ts (no afterContent): the after state is
    /// the old content with the hunk applied; a Write's is its afterContent; a create that
    /// wrote nothing leaves the file absent.
    #[test]
    fn the_after_state_is_worked_out_as_file_rewind_does() {
        let edit = file(
            json!({ "beforeContent": "alpha\n", "existedBefore": true, "path": "/w/a.txt",
            "structuredPatch": [{ "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1,
                "lines": ["-alpha", "+ALPHA"] }] }),
        );
        assert_eq!(
            checkpoint_after_state(&edit),
            CheckpointAfterState::Content("ALPHA\n".to_string())
        );
        let write = file(json!({ "afterContent": "one\n", "afterContentLength": 4,
            "beforeContent": null, "existedBefore": false, "path": "/w/made.txt", "structuredPatch": [] }));
        assert_eq!(
            checkpoint_after_state(&write),
            CheckpointAfterState::Content("one\n".to_string())
        );
        let nothing = file(
            json!({ "beforeContent": null, "existedBefore": false, "path": "/w/x",
            "structuredPatch": [] }),
        );
        assert_eq!(
            checkpoint_after_state(&nothing),
            CheckpointAfterState::Absent
        );
        let misfit = file(
            json!({ "beforeContent": "other\n", "existedBefore": true, "path": "/w/a.txt",
            "structuredPatch": [{ "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1,
                "lines": ["-alpha", "+ALPHA"] }] }),
        );
        assert_eq!(
            checkpoint_after_state(&misfit),
            CheckpointAfterState::Unknown
        );
    }
}
