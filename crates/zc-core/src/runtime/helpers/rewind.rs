//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/rewind.ts` (324 lines): the part
//! the original TUI's two checkpoint commands reach (`/rewind <checkpoint>`, `/fork
//! <checkpoint>`): the file-mutation candidate of a Write or Edit result, the checkpoint
//! artifact's text, the checkpoint selection, the notice bodies and the answers of an
//! unavailable rewind. Pinned by lanes/t2/checkpoint_probe.ts (run 1796137418613).
//!
//! Not ported (the screen has no conversation rewind and no compaction, so nothing reaches
//! them): `selectCheckpointForMessage`, `selectCheckpointsForMessages`,
//! `selectCheckpointForMessages`, `activeSuffixMessageIdsForRewind`,
//! `buildMessageRewindEvaluationItems`, `buildRewindEvaluationItems`,
//! `formatConversationRewindNoticeBody`, `formatWorkspaceForkAtMessageNoticeBody`,
//! `formatConversationForkNoticeBody`. `selectCheckpointForRewind` takes the saved checkpoint
//! payloads (the screen has no event log; the entries hold the same payloads).
//!
//! Deviation (coordinator's decision D9.3): a notice lists a file the restore refused as
//! `refuse <path>` beside the original's `restore <path>` and `delete <path>` lines.

use serde_json::{Map, Value, json};
use zc_contracts::rewind::index::{CheckpointCreatedPayload, RewindScope};

use crate::system_reminder::source::sanitize_system_reminder_body;

/// The checkpoint artifact's content type (its file ends in `.json`).
pub const WORKSPACE_CHECKPOINT_CONTENT_TYPE: &str =
    "application/vnd.zcode.workspace-checkpoint+json";

/// What a file-mutating result says about the one file it changed.
#[derive(Debug, Clone, PartialEq)]
pub struct FileMutationCheckpointCandidate {
    /// The content written (Write; an Edit result has none).
    pub content: Option<String>,
    /// The file.
    pub file_path: String,
    /// The content before the call; `None` when the file did not exist.
    pub original_file: Option<String>,
    /// The hunks of the change, as the result holds them.
    pub structured_patch: Vec<Value>,
    /// The result's `type` (`create`, `update`).
    pub type_: Option<String>,
}

/// `isRuntimeDiffHunk` (helpers/data.ts): four numbers and an array of strings.
fn is_runtime_diff_hunk(value: &Value) -> bool {
    let Some(hunk) = value.as_object() else {
        return false;
    };
    ["oldStart", "oldLines", "newStart", "newLines"]
        .iter()
        .all(|key| hunk.get(*key).is_some_and(Value::is_number))
        && hunk
            .get("lines")
            .and_then(Value::as_array)
            .is_some_and(|lines| lines.iter().all(Value::is_string))
}

/// `getFileMutationCheckpointCandidate`: a result output with a non-empty `filePath`, an array
/// `structuredPatch` of valid hunks and an `originalFile` that is a string or null.
pub fn get_file_mutation_checkpoint_candidate(
    output: &Value,
) -> Option<FileMutationCheckpointCandidate> {
    let output = output.as_object()?;
    let file_path = output.get("filePath")?.as_str()?;
    if file_path.is_empty() {
        return None;
    }
    let patch = output.get("structuredPatch")?.as_array()?;
    let original_file = match output.get("originalFile")? {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        _ => return None,
    };
    if !patch.iter().all(is_runtime_diff_hunk) {
        return None;
    }
    Some(FileMutationCheckpointCandidate {
        content: output
            .get("content")
            .and_then(Value::as_str)
            .map(str::to_string),
        file_path: file_path.to_string(),
        original_file,
        structured_patch: patch.clone(),
        type_: output
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// `stringifyWorkspaceCheckpointArtifact`: `JSON.stringify(artifact, null, 2)` of the one-file
/// artifact, keys in the original's order (`afterContent` and `afterContentLength` only when
/// the result had a content; the length counts UTF-16 units). `created_at` is the ISO time.
pub fn stringify_workspace_checkpoint_artifact(
    candidate: &FileMutationCheckpointCandidate,
    tool_call_id: &str,
    tool_name: &str,
    created_at: &str,
) -> String {
    let mut file = Map::new();
    if let Some(content) = &candidate.content {
        file.insert("afterContent".to_string(), json!(content));
        file.insert(
            "afterContentLength".to_string(),
            json!(content.encode_utf16().count()),
        );
    }
    file.insert("beforeContent".to_string(), json!(candidate.original_file));
    file.insert(
        "existedBefore".to_string(),
        json!(candidate.original_file.is_some()),
    );
    file.insert("path".to_string(), json!(candidate.file_path));
    file.insert(
        "structuredPatch".to_string(),
        Value::Array(candidate.structured_patch.clone()),
    );
    let artifact = json!({
        "createdAt": created_at,
        "files": [Value::Object(file)],
        "kind": "workspace_file_before_change",
        "toolCallId": tool_call_id,
        "toolName": tool_name,
        "version": 1,
    });
    zc_json::stringify::to_string_pretty(&artifact, 2)
}

/// `selectCheckpointForRewind`: the workspace checkpoint with that id, or the latest one.
pub fn select_checkpoint_for_rewind<'a>(
    checkpoints: &'a [CheckpointCreatedPayload],
    checkpoint_id: Option<&str>,
) -> Option<&'a CheckpointCreatedPayload> {
    let mut workspace = checkpoints.iter().filter(|checkpoint| {
        matches!(checkpoint.scope, RewindScope::Workspace | RewindScope::Both)
    });
    match checkpoint_id {
        Some(id) => workspace.find(|checkpoint| checkpoint.checkpoint_id == id),
        None => workspace.next_back(),
    }
}

/// One file a restore wrote, removed or (D9.3) refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredFileLine {
    /// `restore`, `delete` or `refuse`.
    pub action: &'static str,
    /// The file.
    pub path: String,
}

fn file_lines(files: &[RestoredFileLine]) -> String {
    files
        .iter()
        .map(|file| format!("{} {}", file.action, file.path))
        .collect::<Vec<_>>()
        .join("\n")
}

fn notice(lines: &[String]) -> String {
    let lines: Vec<&str> = lines
        .iter()
        .map(String::as_str)
        .filter(|line| !line.is_empty())
        .collect();
    sanitize_system_reminder_body(&lines.join("\n"))
}

/// `formatWorkspaceRewindNoticeBody`; `restoredFiles` counts the files written or removed.
pub fn format_workspace_rewind_notice_body(
    checkpoint: &CheckpointCreatedPayload,
    strategy: &str,
    files: &[RestoredFileLine],
    rewind_id: &str,
) -> String {
    notice(&[
        "Workspace rewind applied.".to_string(),
        format!("rewindId: {rewind_id}"),
        format!("checkpointId: {}", checkpoint.checkpoint_id),
        format!("strategy: {strategy}"),
        format!("restoredFiles: {}", restored_count(files)),
        file_lines(files),
        "Conversation history was not rewritten by this file restore.".to_string(),
    ])
}

/// `formatWorkspaceForkNoticeBody`.
pub fn format_workspace_fork_notice_body(
    checkpoint: &CheckpointCreatedPayload,
    parent_session_id: &str,
    files: &[RestoredFileLine],
) -> String {
    notice(&[
        "This session was forked from a previous session checkpoint.".to_string(),
        format!("parentSessionId: {parent_session_id}"),
        format!("checkpointId: {}", checkpoint.checkpoint_id),
        format!("targetMessageId: {}", checkpoint.message_id),
        format!("restoredSnapshotRef: {}", checkpoint.snapshot_ref),
        format!("restoredFiles: {}", restored_count(files)),
        file_lines(files),
        "Continue from this fork. Do not assume messages after the fork point happened in this session."
            .to_string(),
    ])
}

/// The files a restore wrote or removed (refused ones do not count).
pub fn restored_count(files: &[RestoredFileLine]) -> usize {
    files.iter().filter(|file| file.action != "refuse").count()
}

/// `formatUnavailableRewindResponse` for the reasons the checkpoint commands reach.
pub fn format_unavailable_rewind_response(reason: &str, checkpoint_id: Option<&str>) -> String {
    let target = checkpoint_id.map(|id| format!(" {id}")).unwrap_or_default();
    match reason {
        "no_checkpoint_available" => "No workspace checkpoint is available yet.".to_string(),
        "target_checkpoint_not_found" => format!("Checkpoint{target} was not found."),
        "artifact_store_not_configured" => {
            "Workspace rewind is unavailable because artifact storage is not configured."
                .to_string()
        }
        "checkpoint_snapshot_unavailable" => format!(
            "Checkpoint{target} cannot be restored because its snapshot artifact is unavailable."
        ),
        other => format!("Workspace rewind is unavailable: {other}."),
    }
}

/// `N file` / `N files` of the answers.
pub fn file_count_text(count: usize) -> String {
    format!("{count} file{}", if count == 1 { "" } else { "s" })
}

/// The original's helpers over the runtime's session events, messages and restore results
/// (lane t13): the forms of `selectCheckpointForRewind`, `formatWorkspaceRewindNoticeBody`,
/// `formatWorkspaceForkNoticeBody` and `formatUnavailableRewindResponse` that the runtime
/// methods call, and the items the screen does not reach. The notice bodies go through the
/// same `notice` core as the screen's. Named `rewind_on_runtime`, not `on_runtime`:
/// `helpers/index.rs` glob-re-exports this file beside `helpers/compact.rs`, whose inner module
/// is `on_runtime`, and two globs naming the same module are a hard error
/// (`ambiguous_glob_reexports`).
pub mod rewind_on_runtime {
    use serde::Serialize;
    use zc_contracts::compact::index::{CompactBoundaryPayload, parse_compact_boundary_payload};
    use zc_contracts::errors::index::ContractsError;
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::interfaces::session_store_port::{MessagePart, MessageWithParts};
    use zc_contracts::interfaces::shared::{MessageId, SessionId};
    use zc_contracts::rewind::index::{
        CheckpointCreatedPayload, RewindScope, RewindTargetEvaluation,
        parse_checkpoint_created_payload,
    };

    use super::notice;
    use crate::runtime::types::{
        RuntimeError, WorkspaceFileRewindAction, WorkspaceRewindRestoredFile,
    };

    /// `RewindEvaluationItem`: the items `evaluateRewindTarget` walks (keys in the original's
    /// order; the evaluation reads `id` and `compactBoundary` from the JSON form).
    #[derive(Debug, Clone, PartialEq, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct RewindEvaluationItem {
        /// `compactBoundary`.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub compact_boundary: Option<CompactBoundaryPayload>,
        /// `id`.
        pub id: String,
    }

    /// A thrown `parse...Payload` error as the runtime's error value (`ZodError` for a schema
    /// rejection, `Error` otherwise).
    pub fn contracts_error(error: ContractsError) -> RuntimeError {
        match error {
            ContractsError::Schema(error) => RuntimeError::named("ZodError", error.to_string()),
            ContractsError::Failed(message) => RuntimeError::new(message),
        }
    }

    fn workspace_checkpoints(
        events: &[SessionEvent],
    ) -> Result<Vec<CheckpointCreatedPayload>, RuntimeError> {
        let mut checkpoints = Vec::new();
        for event in events {
            if event.type_ != SessionEventType::CheckpointCreated {
                continue;
            }
            let checkpoint =
                parse_checkpoint_created_payload(&event.payload).map_err(contracts_error)?;
            if matches!(checkpoint.scope, RewindScope::Workspace | RewindScope::Both) {
                checkpoints.push(checkpoint);
            }
        }
        Ok(checkpoints)
    }

    /// `selectCheckpointForRewind(events, checkpointId?)`: the parsed checkpoint payloads go
    /// through the screen's selection (an empty id counts as absent, as `if (checkpointId)`).
    pub fn select_checkpoint_for_rewind(
        events: &[SessionEvent],
        checkpoint_id: Option<&str>,
    ) -> Result<Option<CheckpointCreatedPayload>, RuntimeError> {
        let checkpoints = workspace_checkpoints(events)?;
        let checkpoint_id = checkpoint_id.filter(|id| !id.is_empty());
        Ok(super::select_checkpoint_for_rewind(&checkpoints, checkpoint_id).cloned())
    }

    /// `selectCheckpointForMessage(events, targetMessageId)`.
    pub fn select_checkpoint_for_message(
        events: &[SessionEvent],
        target_message_id: &MessageId,
    ) -> Result<Option<CheckpointCreatedPayload>, RuntimeError> {
        select_checkpoint_for_messages(events, std::slice::from_ref(target_message_id))
    }

    /// `selectCheckpointsForMessages(events, targetMessageIds)`.
    pub fn select_checkpoints_for_messages(
        events: &[SessionEvent],
        target_message_ids: &[MessageId],
    ) -> Result<Vec<CheckpointCreatedPayload>, RuntimeError> {
        if target_message_ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(workspace_checkpoints(events)?
            .into_iter()
            .filter(|checkpoint| {
                target_message_ids
                    .iter()
                    .any(|target| checkpoint_matches_message(checkpoint, target))
            })
            .collect())
    }

    /// `selectCheckpointForMessages(events, targetMessageIds)`.
    pub fn select_checkpoint_for_messages(
        events: &[SessionEvent],
        target_message_ids: &[MessageId],
    ) -> Result<Option<CheckpointCreatedPayload>, RuntimeError> {
        Ok(select_checkpoints_for_messages(events, target_message_ids)?.pop())
    }

    /// `activeSuffixMessageIdsForRewind(messages, targetMessageId)`.
    pub fn active_suffix_message_ids_for_rewind(
        messages: &[MessageWithParts],
        target_message_id: &MessageId,
    ) -> Vec<MessageId> {
        match messages
            .iter()
            .position(|message| message.info.id() == target_message_id)
        {
            Some(index) => messages[index..]
                .iter()
                .map(|message| message.info.id().clone())
                .collect(),
            None => Vec::new(),
        }
    }

    fn checkpoint_matches_message(
        checkpoint: &CheckpointCreatedPayload,
        target_message_id: &MessageId,
    ) -> bool {
        &checkpoint.message_id == target_message_id
            || checkpoint.target_message_id.as_ref() == Some(target_message_id)
            || checkpoint.tool_message_id.as_ref() == Some(target_message_id)
    }

    /// `previewTextFromMessage(message)`: the first non-synthetic text part (else the first
    /// text part), whitespace runs collapsed, cut to 137 UTF-16 units plus `...` above 140.
    pub fn preview_text_from_message(message: &MessageWithParts) -> Option<String> {
        let text_part = message
            .parts
            .iter()
            .find_map(|part| match part {
                MessagePart::Text(text) if text.synthetic != Some(true) => Some(text),
                _ => None,
            })
            .or_else(|| {
                message.parts.iter().find_map(|part| match part {
                    MessagePart::Text(text) => Some(text),
                    _ => None,
                })
            })?;
        let compact = text_part
            .text
            .split(char::is_whitespace)
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if compact.is_empty() {
            return None;
        }
        let units: Vec<u16> = compact.encode_utf16().collect();
        if units.len() > 140 {
            Some(format!("{}...", String::from_utf16_lossy(&units[..137])))
        } else {
            Some(compact)
        }
    }

    /// `buildMessageRewindEvaluationItems(messages)`: the compaction part's boundary (already
    /// the parsed payload type in the store's message shape).
    pub fn build_message_rewind_evaluation_items(
        messages: &[MessageWithParts],
    ) -> Vec<RewindEvaluationItem> {
        messages
            .iter()
            .map(|message| {
                let compact_boundary = message.parts.iter().find_map(|part| match part {
                    MessagePart::Compaction(compaction) => compaction.compact_boundary.clone(),
                    _ => None,
                });
                RewindEvaluationItem {
                    compact_boundary,
                    id: message.info.id().to_string(),
                }
            })
            .collect()
    }

    /// `buildRewindEvaluationItems(events)`.
    pub fn build_rewind_evaluation_items(
        events: &[SessionEvent],
    ) -> Result<Vec<RewindEvaluationItem>, RuntimeError> {
        let mut items = Vec::new();
        for event in events {
            if event.type_ == SessionEventType::CheckpointCreated {
                let checkpoint =
                    parse_checkpoint_created_payload(&event.payload).map_err(contracts_error)?;
                items.push(RewindEvaluationItem {
                    compact_boundary: None,
                    id: checkpoint
                        .target_message_id
                        .unwrap_or(checkpoint.message_id)
                        .to_string(),
                });
                continue;
            }
            if event.type_ == SessionEventType::CompactBoundary {
                let compact_boundary =
                    parse_compact_boundary_payload(&event.payload).map_err(contracts_error)?;
                items.push(RewindEvaluationItem {
                    id: format!("compact_boundary:{}", compact_boundary.boundary_id),
                    compact_boundary: Some(compact_boundary),
                });
            }
        }
        Ok(items)
    }

    fn restored_file_lines(files: &[WorkspaceRewindRestoredFile]) -> String {
        files
            .iter()
            .map(|file| {
                let action = match file.action {
                    WorkspaceFileRewindAction::Restore => "restore",
                    WorkspaceFileRewindAction::Delete => "delete",
                };
                format!("{action} {}", file.path)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// `formatConversationRewindNoticeBody(options)`.
    pub fn format_conversation_rewind_notice_body(
        kept_message_count: u64,
        preview: Option<&str>,
        rewind_id: &str,
        target_message_id: &MessageId,
    ) -> String {
        notice(&[
            "Conversation rewind applied.".to_string(),
            format!("rewindId: {rewind_id}"),
            format!("targetMessageId: {target_message_id}"),
            format!("keptMessageCount: {kept_message_count}"),
            preview
                .filter(|preview| !preview.is_empty())
                .map(|preview| format!("rewoundPromptPreview: {preview}"))
                .unwrap_or_default(),
            "Continue from the conversation state before the target user message. Do not assume messages after that target happened in this active branch.".to_string(),
        ])
    }

    /// `formatWorkspaceRewindNoticeBody(options)`.
    pub fn format_workspace_rewind_notice_body(
        checkpoint: &CheckpointCreatedPayload,
        evaluation: &RewindTargetEvaluation,
        restored_files: &[WorkspaceRewindRestoredFile],
        rewind_id: &str,
    ) -> String {
        notice(&[
            "Workspace rewind applied.".to_string(),
            format!("rewindId: {rewind_id}"),
            format!("checkpointId: {}", checkpoint.checkpoint_id),
            format!("strategy: {}", evaluation.strategy.as_str()),
            format!("restoredFiles: {}", restored_files.len()),
            restored_file_lines(restored_files),
            "Conversation history was not rewritten by this file restore.".to_string(),
        ])
    }

    /// `formatWorkspaceForkNoticeBody(options)`.
    pub fn format_workspace_fork_notice_body(
        checkpoint: &CheckpointCreatedPayload,
        parent_session_id: &SessionId,
        restored_files: &[WorkspaceRewindRestoredFile],
    ) -> String {
        notice(&[
            "This session was forked from a previous session checkpoint.".to_string(),
            format!("parentSessionId: {parent_session_id}"),
            format!("checkpointId: {}", checkpoint.checkpoint_id),
            format!("targetMessageId: {}", checkpoint.message_id),
            format!("restoredSnapshotRef: {}", checkpoint.snapshot_ref),
            format!("restoredFiles: {}", restored_files.len()),
            restored_file_lines(restored_files),
            "Continue from this fork. Do not assume messages after the fork point happened in this session.".to_string(),
        ])
    }

    /// `formatWorkspaceForkAtMessageNoticeBody(options)`.
    pub fn format_workspace_fork_at_message_notice_body(
        parent_session_id: &SessionId,
        restored_files: &[WorkspaceRewindRestoredFile],
        target_message_id: &MessageId,
        undone_checkpoint_count: usize,
    ) -> String {
        notice(&[
            "This session was forked from a previous session message.".to_string(),
            format!("parentSessionId: {parent_session_id}"),
            format!("targetMessageId: {target_message_id}"),
            format!("undoneCheckpointCount: {undone_checkpoint_count}"),
            format!("restoredFiles: {}", restored_files.len()),
            restored_file_lines(restored_files),
            "Workspace files changed after the fork point were restored to their state at the fork point.".to_string(),
            "Continue from this fork. Do not assume messages after the fork point happened in this session.".to_string(),
        ])
    }

    /// `formatConversationForkNoticeBody(options)`.
    pub fn format_conversation_fork_notice_body(
        parent_session_id: &SessionId,
        target_message_id: &MessageId,
    ) -> String {
        notice(&[
            "This session was forked from a previous session message.".to_string(),
            format!("parentSessionId: {parent_session_id}"),
            format!("targetMessageId: {target_message_id}"),
            "No workspace checkpoint was restored for this fork.".to_string(),
            "Continue from this fork. Do not assume messages after the fork point happened in this session.".to_string(),
        ])
    }

    /// `formatUnavailableRewindResponse(reason, checkpointId?, targetMessageId?)`, every
    /// reason of the original (empty ids count as absent, as the original's truthiness test).
    pub fn format_unavailable_rewind_response(
        reason: &str,
        checkpoint_id: Option<&str>,
        target_message_id: Option<&str>,
    ) -> String {
        let target = checkpoint_id
            .filter(|id| !id.is_empty())
            .map(|id| format!(" {id}"))
            .unwrap_or_default();
        let target_message_id = target_message_id.filter(|id| !id.is_empty());
        let message_target = target_message_id
            .map(|id| format!(" {id}"))
            .unwrap_or_default();
        match reason {
            "no_checkpoint_available" => "No workspace checkpoint is available yet.".to_string(),
            "target_checkpoint_not_found" => match target_message_id {
                Some(_) => {
                    format!("No workspace checkpoint was found for message{message_target}.")
                }
                None => format!("Checkpoint{target} was not found."),
            },
            "target_message_not_found" => {
                format!(
                    "Message{message_target} is not available in the active conversation branch."
                )
            }
            "target_message_is_not_user_prompt" => {
                format!("Message{message_target} is not a rewindable user prompt.")
            }
            "conversation_rewind_requires_session_store" => {
                "Conversation rewind is unavailable because session storage is not configured."
                    .to_string()
            }
            "artifact_store_not_configured" => {
                "Workspace rewind is unavailable because artifact storage is not configured."
                    .to_string()
            }
            "file_system_port_not_configured" => {
                "Workspace rewind is unavailable because file-system access is not configured."
                    .to_string()
            }
            "checkpoint_snapshot_unavailable" => format!(
                "Checkpoint{target} cannot be restored because its snapshot artifact is unavailable."
            ),
            "target_covered_by_compact_requires_fork" => {
                let shown = if message_target.is_empty() {
                    &target
                } else {
                    &message_target
                };
                format!(
                    "Message{shown} is covered by compact for conversation rewind; create a fork to rewind conversation history."
                )
            }
            other => format!("Workspace rewind is unavailable: {other}."),
        }
    }

    /// Expected values printed by lanes/t13/rewind_helpers_probe.ts (run 2026-12-08).
    #[cfg(test)]
    mod tests {
        use serde_json::json;

        use super::*;
        use zc_contracts::rewind::index::{RewindStrategy, RewindTargetStatus};

        fn event(type_: &str, payload: serde_json::Value) -> SessionEvent {
            serde_json::from_value(json!({
                "id": "evt", "sessionId": "ses", "type": type_,
                "timestamp": "2026-01-01T00:00:00.000Z", "traceId": "tr",
                "sequenceNumber": 0, "payload": payload,
            }))
            .expect("a session event")
        }

        fn checkpoint() -> CheckpointCreatedPayload {
            serde_json::from_value(json!({ "checkpointId": "cp_1", "messageId": "msg_1",
                "targetMessageId": "msg_0", "scope": "workspace", "snapshotRef": "artifact://snap" }))
            .expect("a checkpoint")
        }

        fn events() -> Vec<SessionEvent> {
            vec![
                event(
                    "checkpoint_created",
                    serde_json::to_value(checkpoint()).unwrap(),
                ),
                event("turn_started", json!({})),
                event(
                    "checkpoint_created",
                    json!({ "checkpointId": "cp_2", "messageId": "msg_2",
                        "scope": "conversation", "snapshotRef": "s2" }),
                ),
            ]
        }

        fn restored() -> Vec<WorkspaceRewindRestoredFile> {
            vec![
                WorkspaceRewindRestoredFile {
                    action: WorkspaceFileRewindAction::Restore,
                    bytes_written: Some(3),
                    path: "/w/a.txt".into(),
                },
                WorkspaceRewindRestoredFile {
                    action: WorkspaceFileRewindAction::Delete,
                    bytes_written: None,
                    path: "/w/b.txt".into(),
                },
            ]
        }

        #[test]
        fn unavailable_answers_equal_the_probe() {
            let rows = [
                (
                    "no_checkpoint_available",
                    "No workspace checkpoint is available yet.",
                    "No workspace checkpoint is available yet.",
                    "No workspace checkpoint is available yet.",
                    "No workspace checkpoint is available yet.",
                ),
                (
                    "target_checkpoint_not_found",
                    "Checkpoint was not found.",
                    "Checkpoint cp_1 was not found.",
                    "No workspace checkpoint was found for message msg_9.",
                    "No workspace checkpoint was found for message msg_9.",
                ),
                (
                    "target_message_not_found",
                    "Message is not available in the active conversation branch.",
                    "Message is not available in the active conversation branch.",
                    "Message msg_9 is not available in the active conversation branch.",
                    "Message msg_9 is not available in the active conversation branch.",
                ),
                (
                    "target_message_is_not_user_prompt",
                    "Message is not a rewindable user prompt.",
                    "Message is not a rewindable user prompt.",
                    "Message msg_9 is not a rewindable user prompt.",
                    "Message msg_9 is not a rewindable user prompt.",
                ),
                (
                    "conversation_rewind_requires_session_store",
                    "Conversation rewind is unavailable because session storage is not configured.",
                    "Conversation rewind is unavailable because session storage is not configured.",
                    "Conversation rewind is unavailable because session storage is not configured.",
                    "Conversation rewind is unavailable because session storage is not configured.",
                ),
                (
                    "artifact_store_not_configured",
                    "Workspace rewind is unavailable because artifact storage is not configured.",
                    "Workspace rewind is unavailable because artifact storage is not configured.",
                    "Workspace rewind is unavailable because artifact storage is not configured.",
                    "Workspace rewind is unavailable because artifact storage is not configured.",
                ),
                (
                    "file_system_port_not_configured",
                    "Workspace rewind is unavailable because file-system access is not configured.",
                    "Workspace rewind is unavailable because file-system access is not configured.",
                    "Workspace rewind is unavailable because file-system access is not configured.",
                    "Workspace rewind is unavailable because file-system access is not configured.",
                ),
                (
                    "checkpoint_snapshot_unavailable",
                    "Checkpoint cannot be restored because its snapshot artifact is unavailable.",
                    "Checkpoint cp_1 cannot be restored because its snapshot artifact is unavailable.",
                    "Checkpoint cp_1 cannot be restored because its snapshot artifact is unavailable.",
                    "Checkpoint cannot be restored because its snapshot artifact is unavailable.",
                ),
                (
                    "target_covered_by_compact_requires_fork",
                    "Message is covered by compact for conversation rewind; create a fork to rewind conversation history.",
                    "Message cp_1 is covered by compact for conversation rewind; create a fork to rewind conversation history.",
                    "Message msg_9 is covered by compact for conversation rewind; create a fork to rewind conversation history.",
                    "Message msg_9 is covered by compact for conversation rewind; create a fork to rewind conversation history.",
                ),
                (
                    "something_else",
                    "Workspace rewind is unavailable: something_else.",
                    "Workspace rewind is unavailable: something_else.",
                    "Workspace rewind is unavailable: something_else.",
                    "Workspace rewind is unavailable: something_else.",
                ),
            ];
            for (reason, none, checkpoint, both, message) in rows {
                assert_eq!(format_unavailable_rewind_response(reason, None, None), none);
                assert_eq!(
                    format_unavailable_rewind_response(reason, Some("cp_1"), None),
                    checkpoint
                );
                assert_eq!(
                    format_unavailable_rewind_response(reason, Some("cp_1"), Some("msg_9")),
                    both
                );
                assert_eq!(
                    format_unavailable_rewind_response(reason, None, Some("msg_9")),
                    message
                );
            }
        }

        #[test]
        fn notice_bodies_equal_the_probe() {
            let evaluation = RewindTargetEvaluation {
                allowed_scopes: Vec::new(),
                compact_boundary: None,
                compact_boundary_id: None,
                reason: "r".into(),
                strategy: RewindStrategy::ActiveChain,
                target_status: RewindTargetStatus::ActiveChain,
            };
            let files = restored();
            assert_eq!(
                format_workspace_rewind_notice_body(&checkpoint(), &evaluation, &files, "rewind_x"),
                "Workspace rewind applied.\nrewindId: rewind_x\ncheckpointId: cp_1\nstrategy: active_chain\nrestoredFiles: 2\nrestore /w/a.txt\ndelete /w/b.txt\nConversation history was not rewritten by this file restore."
            );
            assert_eq!(
                format_workspace_fork_notice_body(&checkpoint(), &"ses_p".to_string(), &files),
                "This session was forked from a previous session checkpoint.\nparentSessionId: ses_p\ncheckpointId: cp_1\ntargetMessageId: msg_1\nrestoredSnapshotRef: artifact://snap\nrestoredFiles: 2\nrestore /w/a.txt\ndelete /w/b.txt\nContinue from this fork. Do not assume messages after the fork point happened in this session."
            );
            assert_eq!(
                format_workspace_fork_at_message_notice_body(
                    &"ses_p".to_string(),
                    &files,
                    &"msg_3".to_string(),
                    2
                ),
                "This session was forked from a previous session message.\nparentSessionId: ses_p\ntargetMessageId: msg_3\nundoneCheckpointCount: 2\nrestoredFiles: 2\nrestore /w/a.txt\ndelete /w/b.txt\nWorkspace files changed after the fork point were restored to their state at the fork point.\nContinue from this fork. Do not assume messages after the fork point happened in this session."
            );
            assert_eq!(
                format_conversation_fork_notice_body(&"ses_p".to_string(), &"msg_3".to_string()),
                "This session was forked from a previous session message.\nparentSessionId: ses_p\ntargetMessageId: msg_3\nNo workspace checkpoint was restored for this fork.\nContinue from this fork. Do not assume messages after the fork point happened in this session."
            );
            assert_eq!(
                format_conversation_rewind_notice_body(
                    4,
                    Some("hi there"),
                    "rewind_x",
                    &"msg_3".to_string()
                ),
                "Conversation rewind applied.\nrewindId: rewind_x\ntargetMessageId: msg_3\nkeptMessageCount: 4\nrewoundPromptPreview: hi there\nContinue from the conversation state before the target user message. Do not assume messages after that target happened in this active branch."
            );
            assert_eq!(
                format_conversation_rewind_notice_body(0, None, "rewind_x", &"msg_3".to_string()),
                "Conversation rewind applied.\nrewindId: rewind_x\ntargetMessageId: msg_3\nkeptMessageCount: 0\nContinue from the conversation state before the target user message. Do not assume messages after that target happened in this active branch."
            );
        }

        #[test]
        fn selection_and_evaluation_items_equal_the_probe() {
            let events = events();
            let id = |selected: Option<CheckpointCreatedPayload>| selected.map(|c| c.checkpoint_id);
            assert_eq!(
                id(select_checkpoint_for_rewind(&events, None).unwrap()).as_deref(),
                Some("cp_1")
            );
            assert_eq!(
                id(select_checkpoint_for_rewind(&events, Some("cp_1")).unwrap()).as_deref(),
                Some("cp_1")
            );
            assert_eq!(
                id(select_checkpoint_for_rewind(&events, Some("cp_2")).unwrap()),
                None
            );
            let items = build_rewind_evaluation_items(&events).unwrap();
            assert_eq!(
                serde_json::to_string(&items).unwrap(),
                r#"[{"id":"msg_0"},{"id":"msg_2"}]"#
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkpoint(id: &str, scope: RewindScope) -> CheckpointCreatedPayload {
        serde_json::from_value(json!({
            "checkpointId": id, "messageId": "msg_a", "scope": scope,
            "snapshotRef": "zcode-artifact://sess_a/tool-result-x",
        }))
        .expect("a payload")
    }

    #[test]
    fn a_write_and_an_edit_result_are_candidates_and_others_are_not() {
        let write = json!({ "type": "create", "filePath": "/w/made.txt", "content": "one\n",
            "structuredPatch": [], "originalFile": null });
        let candidate = get_file_mutation_checkpoint_candidate(&write).expect("a candidate");
        assert_eq!(candidate.content.as_deref(), Some("one\n"));
        assert_eq!(candidate.original_file, None);
        let edit = json!({ "filePath": "/w/a.txt", "originalFile": "alpha\n",
            "structuredPatch": [{ "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1,
                "lines": ["-alpha", "+ALPHA"] }] });
        assert!(get_file_mutation_checkpoint_candidate(&edit).is_some());
        for output in [
            json!("text"),
            json!({ "filePath": "", "structuredPatch": [], "originalFile": null }),
            json!({ "filePath": "/w/a", "structuredPatch": [{ "oldStart": 1 }], "originalFile": null }),
            json!({ "filePath": "/w/a", "structuredPatch": [], "originalFile": 3 }),
            json!({ "filePath": "/w/a", "structuredPatch": [] }),
        ] {
            assert_eq!(
                get_file_mutation_checkpoint_candidate(&output),
                None,
                "{output}"
            );
        }
    }

    /// The Write artifact of lanes/t2/db_inventory_probe.ts run 1796133903946 (461 bytes with
    /// its machine path; here a placeholder path).
    #[test]
    fn the_artifact_text_is_the_originals() {
        let write = json!({ "filePath": "/w/out.txt", "content": "x\n", "structuredPatch": [],
            "originalFile": null });
        let candidate = get_file_mutation_checkpoint_candidate(&write).expect("a candidate");
        let text = stringify_workspace_checkpoint_artifact(
            &candidate,
            "call_write",
            "Write",
            "2026-12-01T00:00:00.000Z",
        );
        assert_eq!(
            text,
            "{\n  \"createdAt\": \"2026-12-01T00:00:00.000Z\",\n  \"files\": [\n    {\n      \"afterContent\": \"x\\n\",\n      \"afterContentLength\": 2,\n      \"beforeContent\": null,\n      \"existedBefore\": false,\n      \"path\": \"/w/out.txt\",\n      \"structuredPatch\": []\n    }\n  ],\n  \"kind\": \"workspace_file_before_change\",\n  \"toolCallId\": \"call_write\",\n  \"toolName\": \"Write\",\n  \"version\": 1\n}"
        );
    }

    #[test]
    fn the_latest_or_the_named_checkpoint_is_selected() {
        let list = [
            checkpoint("checkpoint_1", RewindScope::Workspace),
            checkpoint("checkpoint_2", RewindScope::Conversation),
            checkpoint("checkpoint_3", RewindScope::Workspace),
        ];
        let id = |c: Option<&CheckpointCreatedPayload>| c.map(|c| c.checkpoint_id.clone());
        assert_eq!(
            id(select_checkpoint_for_rewind(&list, None)),
            Some("checkpoint_3".into())
        );
        assert_eq!(
            id(select_checkpoint_for_rewind(&list, Some("checkpoint_1"))),
            Some("checkpoint_1".into())
        );
        assert_eq!(
            id(select_checkpoint_for_rewind(&list, Some("checkpoint_2"))),
            None
        );
        assert_eq!(
            format_unavailable_rewind_response(
                "target_checkpoint_not_found",
                Some("checkpoint_nope")
            ),
            "Checkpoint checkpoint_nope was not found."
        );
    }
}
