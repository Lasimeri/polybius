//! Port of `apps/zcode-cli/packages/cli/src/command-center/selections.ts` (96 lines): the lists a
//! command without its argument offers.

use zc_tui::types::{TuiSelection, TuiSelectionItem, TuiSelectionPlacement};

use crate::command_center::types::{
    CommandCenterCheckpoint, CommandCenterSession, CommandCenterTarget,
};
use crate::command_center::utils::{format_time, short_id, short_text};

/// `action` of `buildCheckpointSelection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointAction {
    /// `fork`.
    Fork,
    /// `rewind`.
    Rewind,
}

/// `buildSessionSelection(sessions)`.
pub fn build_session_selection(sessions: &[CommandCenterSession]) -> TuiSelection {
    TuiSelection {
        empty_message: "No saved sessions found for this directory.".to_string(),
        filterable: None,
        help: Some("Type to filter, Up/Down choose, Enter resumes, Esc cancels".to_string()),
        items: sessions.iter().map(session_to_selection_item).collect(),
        placement: Some(TuiSelectionPlacement::Composer),
        prompt: "Choose a session to resume.".to_string(),
        selected_index: None,
        title: "Resume Session".to_string(),
    }
}

fn session_to_selection_item(session: &CommandCenterSession) -> TuiSelectionItem {
    let parent = session.parent_id.as_deref().filter(|id| !id.is_empty());
    let fork_meta = parent.map_or_else(
        || "root".to_string(),
        |parent| format!("fork of {}", short_id(parent)),
    );
    TuiSelectionItem {
        command: format!("/resume {}", session.id),
        disabled_reason: None,
        id: session.id.clone(),
        input: None,
        keywords: vec![
            session.directory.clone(),
            session.title.clone(),
            session.parent_id.clone().unwrap_or_default(),
        ],
        meta: Some(format!(
            "{} | {fork_meta}",
            format_time(session.updated_at.value())
        )),
        pending: None,
        primary: if session.title.is_empty() {
            session.id.clone()
        } else {
            session.title.clone()
        },
        secondary: Some(format!("{} | {}", short_id(&session.id), session.directory)),
    }
}

/// `buildCheckpointSelection(action, checkpoints)`.
pub fn build_checkpoint_selection(
    action: CheckpointAction,
    checkpoints: &[CommandCenterCheckpoint],
) -> TuiSelection {
    let fork = action == CheckpointAction::Fork;
    let verb = if fork { "fork from" } else { "rewind to" };
    TuiSelection {
        empty_message: "No workspace checkpoints are available yet.".to_string(),
        filterable: None,
        help: Some(format!(
            "Type to filter, Up/Down choose, Enter {verb}, Esc cancels"
        )),
        items: checkpoints
            .iter()
            .map(|checkpoint| checkpoint_to_selection_item(action, checkpoint))
            .collect(),
        placement: (!fork).then_some(TuiSelectionPlacement::Composer),
        prompt: format!("Choose a checkpoint to {verb}."),
        selected_index: None,
        title: if fork {
            "Fork From Checkpoint"
        } else {
            "Rewind To Checkpoint"
        }
        .to_string(),
    }
}

fn checkpoint_to_selection_item(
    action: CheckpointAction,
    checkpoint: &CommandCenterCheckpoint,
) -> TuiSelectionItem {
    let name = match action {
        CheckpointAction::Fork => "fork",
        CheckpointAction::Rewind => "rewind",
    };
    let file_count = match checkpoint.file_count {
        None => "unknown files".to_string(),
        Some(1) => "1 file".to_string(),
        Some(count) => format!("{count} files"),
    };
    let boundary = checkpoint.compact_boundary_id.as_deref();
    let compact = if checkpoint.covered_by_compact == Some(true) {
        format!(" | compact {}", boundary.unwrap_or("covered"))
    } else {
        String::new()
    };
    TuiSelectionItem {
        command: format!("/{name} {}", checkpoint.checkpoint_id),
        disabled_reason: None,
        id: checkpoint.checkpoint_id.clone(),
        input: None,
        keywords: vec![
            checkpoint.message_id.clone(),
            checkpoint.scope.clone(),
            boundary.unwrap_or_default().to_string(),
            checkpoint.preview.clone().unwrap_or_default(),
        ],
        meta: Some(format!(
            "{file_count} | {}{compact}",
            format_time(checkpoint.created_at.value())
        )),
        pending: None,
        primary: checkpoint
            .preview
            .clone()
            .unwrap_or_else(|| format!("message {}", short_id(&checkpoint.message_id))),
        secondary: Some(short_id(&checkpoint.checkpoint_id)),
    }
}

/// `buildTargetReplaceSelection(existing, objective)`.
pub fn build_target_replace_selection(
    existing: &CommandCenterTarget,
    objective: &str,
) -> TuiSelection {
    TuiSelection {
        empty_message: "No goal replacement actions are available.".to_string(),
        filterable: None,
        help: Some("Enter replaces the current goal, Esc cancels".to_string()),
        items: vec![TuiSelectionItem {
            command: format!("/goal replace {objective}"),
            disabled_reason: None,
            id: "replace-goal".to_string(),
            input: None,
            keywords: vec![objective.to_string(), existing.objective.clone()],
            meta: Some(format!("Current: {}", short_text(&existing.objective, 80))),
            pending: None,
            primary: "Replace current goal".to_string(),
            secondary: Some(short_text(objective, 100)),
        }],
        placement: None,
        prompt: "Replace the current goal?".to_string(),
        selected_index: None,
        title: "Replace Goal".to_string(),
    }
}
