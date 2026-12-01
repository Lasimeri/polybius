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
