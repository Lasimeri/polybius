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
