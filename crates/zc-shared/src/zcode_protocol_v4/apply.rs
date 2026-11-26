//! Port of `packages/shared/src/zcode-protocol-v4/apply.ts`: the canonical implementation of
//! delta application semantics (pure functions).
//!
//! This is part of the protocol semantics: the "semantic preservation" of coalesce is judged by
//! this function: `applyAll(s, coalesce(ds))` must equal `applyAll(s, ds)` byte for byte (golden
//! tests). The client store's apply logic is a hosted rewrite of this function and must not add
//! branches.
//!
//! Differences from the TypeScript: the immutable variant takes the snapshot by reference and
//! returns a new one; `{ ...snapshot, ...delta.patch }` assigns every present key of the
//! [`StatePatch`] (a `null` of a nullable key clears the field).

use std::collections::HashMap;

use super::core::StreamablePath;
use super::delta::{ConversationDelta, StatePatch};
use super::rows::ConversationRow;
use super::snapshot::ConversationSnapshot;
use super::workflow_runs_delta::{apply_workflow_run_removed, apply_workflow_run_updated};

/// Only for batch reduction on the server inside an unpublished candidate snapshot.
///
/// When cold recovery calls the immutable apply one by one, every append / upsert copies
/// rows.window, which grows with the history, and searches the rowId linearly again; long
/// sessions degrade to O(N^2). The candidate snapshot is not visible yet, so inside this explicit
/// isolation boundary the same array and an incremental index can be reused; ordinary clients
/// keep the immutable semantics above, so a published snapshot cannot be altered by later events.
#[derive(Debug, Clone, PartialEq)]
pub struct MutableConversationSnapshotAccumulator {
    /// The candidate snapshot.
    pub snapshot: ConversationSnapshot,
    /// The window index of every row id.
    pub row_index_by_id: HashMap<u64, usize>,
}

fn row_id(row: &ConversationRow) -> u64 {
    row.base().row_id
}

/// `createMutableConversationSnapshotAccumulator`.
pub fn create_mutable_conversation_snapshot_accumulator(
    snapshot: &ConversationSnapshot,
) -> MutableConversationSnapshotAccumulator {
    let snapshot = snapshot.clone();
    let row_index_by_id = snapshot
        .rows
        .window
        .iter()
        .enumerate()
        .map(|(index, row)| (row_id(row), index))
        .collect();
    MutableConversationSnapshotAccumulator {
        snapshot,
        row_index_by_id,
    }
}

// row.delta is only allowed on streaming rows (the invariant of section 4.4.4, guaranteed by the
// server). This function implements it with the protocol semantics: a missing path / row is a
// no-op (section 4.3: a patch hitting a row that is not loaded is a no-op).
fn append_to_row(row: &ConversationRow, path: StreamablePath, append: &str) -> ConversationRow {
    let mut next = row.clone();
    match (path, &mut next) {
        (StreamablePath::Text, ConversationRow::AssistantText(row)) => row.text.push_str(append),
        (StreamablePath::Text, ConversationRow::Reasoning(row)) => row.text.push_str(append),
        (StreamablePath::InputText, ConversationRow::ToolCall(row)) => {
            row.input_text.push_str(append);
        }
        (StreamablePath::OutputText, ConversationRow::ToolCall(row)) => {
            if let Some(output) = row.output.as_mut() {
                output.text.push_str(append);
            }
        }
        (StreamablePath::SummaryText, ConversationRow::Subagent(row)) => {
            row.summary_text.push_str(append);
        }
        _ => {}
    }
    next
}

/// Assigns every present key of a state patch (key-level whole replacement, never a deep merge).
fn apply_state_patch(snapshot: &mut ConversationSnapshot, patch: &StatePatch) {
    if let Some(value) = &patch.runtime_initialization {
        snapshot.runtime_initialization = Some(value.clone());
    }
    if let Some(value) = patch.revision {
        snapshot.revision = value;
    }
    if let Some(value) = &patch.control {
        snapshot.control = value.clone();
    }
    if let Some(value) = &patch.shared_context_import {
        snapshot.shared_context_import = Some(value.clone());
    }
    if let Some(value) = &patch.availability {
        snapshot.availability = value.clone();
    }
    if let Some(value) = &patch.input_routing {
        snapshot.input_routing = value.clone();
    }
    if let Some(value) = &patch.meta {
        snapshot.meta = value.clone();
    }
    if let Some(value) = &patch.config {
        snapshot.config = value.clone();
    }
    if patch.model_transition.is_specified() {
        snapshot.model_transition = patch.model_transition.value_ref().cloned();
    }
    if let Some(value) = &patch.usage {
        snapshot.usage = value.clone();
    }
    if let Some(value) = &patch.queue {
        snapshot.queue = value.clone();
    }
    if let Some(value) = &patch.pending_interactions {
        snapshot.pending_interactions = value.clone();
    }
    if let Some(value) = &patch.pending_commands {
        snapshot.pending_commands = value.clone();
    }
    if let Some(value) = &patch.background_works {
        snapshot.background_works = value.clone();
    }
    if let Some(value) = &patch.subagents {
        snapshot.subagents = Some(value.clone());
    }
    if let Some(value) = &patch.workflow_runs {
        snapshot.workflow_runs = Some(value.clone());
    }
    if patch.goal.is_specified() {
        snapshot.goal = patch.goal.value_ref().cloned();
    }
    if patch.plan.is_specified() {
        snapshot.plan = patch.plan.value_ref().cloned();
    }
    if patch.workspace_hook_admission.is_specified() {
        snapshot.workspace_hook_admission = patch.workspace_hook_admission.value_ref().cloned();
    }
}

/// `row.removed` on a window: keeps the rows before `from_row_id` and fixes the counters.
fn remove_rows(snapshot: &mut ConversationSnapshot, from_row_id: u64) {
    let before = snapshot.rows.window.len();
    snapshot.rows.window.retain(|row| row_id(row) < from_row_id);
    let removed = (before - snapshot.rows.window.len()) as u64;
    let removes_entire_active_branch = snapshot
        .rows
        .first_row_id
        .is_some_and(|first_row_id| from_row_id <= first_row_id);
    // After rewinding the first turn rowIds keep increasing monotonically; keeping the old
    // firstRowId would make the UI mistake the rowId gap the old branch left for "load earlier".
    // Both the full window and the tail window must clear the active-branch paging anchor and the
    // count when cutting from the first row; the next append establishes a new first row.
    if removes_entire_active_branch {
        snapshot.rows.total_count = 0;
        snapshot.rows.first_row_id = None;
    } else {
        snapshot.rows.total_count = snapshot.rows.total_count.saturating_sub(removed);
    }
}

/// Applies one delta and returns the new snapshot (the input is not modified).
pub fn apply_conversation_delta(
    snapshot: &ConversationSnapshot,
    delta: &ConversationDelta,
) -> ConversationSnapshot {
    let mut next = snapshot.clone();
    match delta {
        ConversationDelta::RowAppended(delta) => {
            next.rows.first_row_id = next.rows.first_row_id.or(Some(row_id(&delta.row)));
            next.rows.window.push(delta.row.clone());
            next.rows.total_count += 1;
        }
        ConversationDelta::RowUpserted(delta) => {
            let target = row_id(&delta.row);
            // Section 4.3: a rowId that is not loaded is a no-op (evicted rows can only be fetched
            // back through rows/range).
            if let Some(index) = next
                .rows
                .window
                .iter()
                .position(|row| row_id(row) == target)
            {
                next.rows.window[index] = delta.row.clone();
            }
        }
        ConversationDelta::RowRemoved(delta) => remove_rows(&mut next, delta.from_row_id),
        ConversationDelta::RowDelta(delta) => {
            if let Some(index) = next
                .rows
                .window
                .iter()
                .position(|row| row_id(row) == delta.row_id)
            {
                next.rows.window[index] =
                    append_to_row(&next.rows.window[index], delta.path, &delta.append);
            }
        }
        // Key-level whole replacement: keys present in the patch overwrite, never a deep merge.
        ConversationDelta::StateUpdated(delta) => apply_state_patch(&mut next, &delta.patch),
        // Live-only notifications / mailbox deliveries: the snapshot does not change, the
        // renderer dispatches them separately.
        ConversationDelta::PluginUiResourceUpdated(_)
        | ConversationDelta::PluginUiResourceListChanged(_)
        | ConversationDelta::PluginUiInstanceClosed(_)
        | ConversationDelta::PluginUiAppToolCall(_) => {}
        // workflowRuns is the only state key with an incremental opening (the comment in
        // delta.ts says why). The rules live entirely in workflow-runs-delta.ts: both twins only
        // forward to it, so their semantics have no room to drift apart.
        ConversationDelta::WorkflowRunUpdated(delta) => {
            next.workflow_runs = Some(apply_workflow_run_updated(
                snapshot.workflow_runs.as_ref(),
                delta,
            ));
        }
        ConversationDelta::WorkflowRunRemoved(delta) => {
            next.workflow_runs = Some(apply_workflow_run_removed(
                snapshot.workflow_runs.as_ref(),
                delta,
            ));
        }
    }
    next
}

/// Applies a sequence of deltas in order.
pub fn apply_conversation_deltas(
    snapshot: &ConversationSnapshot,
    deltas: &[ConversationDelta],
) -> ConversationSnapshot {
    let mut current = snapshot.clone();
    for delta in deltas {
        current = apply_conversation_delta(&current, delta);
    }
    current
}

/// Applies one delta in place on an unpublished candidate snapshot; the semantics must equal
/// [`apply_conversation_delta`]. The caller must not keep calling this after exposing
/// `accumulator.snapshot` to subscribers.
pub fn apply_conversation_delta_mutable(
    accumulator: &mut MutableConversationSnapshotAccumulator,
    delta: &ConversationDelta,
) {
    let snapshot = &mut accumulator.snapshot;
    match delta {
        ConversationDelta::RowAppended(delta) => {
            let id = row_id(&delta.row);
            accumulator
                .row_index_by_id
                .insert(id, snapshot.rows.window.len());
            snapshot.rows.window.push(delta.row.clone());
            snapshot.rows.total_count += 1;
            snapshot.rows.first_row_id = snapshot.rows.first_row_id.or(Some(id));
        }
        ConversationDelta::RowUpserted(delta) => {
            if let Some(&index) = accumulator.row_index_by_id.get(&row_id(&delta.row))
                && let Some(slot) = snapshot.rows.window.get_mut(index)
            {
                *slot = delta.row.clone();
            }
        }
        ConversationDelta::RowRemoved(delta) => {
            remove_rows(snapshot, delta.from_row_id);
            accumulator.row_index_by_id = snapshot
                .rows
                .window
                .iter()
                .enumerate()
                .map(|(index, row)| (row_id(row), index))
                .collect();
        }
        ConversationDelta::RowDelta(delta) => {
            if let Some(&index) = accumulator.row_index_by_id.get(&delta.row_id)
                && let Some(target) = snapshot.rows.window.get(index)
            {
                snapshot.rows.window[index] = append_to_row(target, delta.path, &delta.append);
            }
        }
        // The same as the immutable implementation: present patch keys are replaced whole, never
        // deep-merged.
        ConversationDelta::StateUpdated(delta) => apply_state_patch(snapshot, &delta.patch),
        ConversationDelta::PluginUiResourceUpdated(_)
        | ConversationDelta::PluginUiResourceListChanged(_)
        | ConversationDelta::PluginUiInstanceClosed(_)
        | ConversationDelta::PluginUiAppToolCall(_) => {}
        // The same pure function as the immutable implementation: workflowRuns is a state key,
        // not the rows window, there is no "append in place" to optimize, and
        // accumulator.snapshot is the candidate snapshot's own object, so assigning a new
        // container cannot touch a published snapshot.
        ConversationDelta::WorkflowRunUpdated(delta) => {
            snapshot.workflow_runs = Some(apply_workflow_run_updated(
                snapshot.workflow_runs.as_ref(),
                delta,
            ));
        }
        ConversationDelta::WorkflowRunRemoved(delta) => {
            snapshot.workflow_runs = Some(apply_workflow_run_removed(
                snapshot.workflow_runs.as_ref(),
                delta,
            ));
        }
    }
}

/// Applies a sequence of deltas in place, only for an unpublished candidate snapshot.
pub fn apply_conversation_deltas_mutable(
    accumulator: &mut MutableConversationSnapshotAccumulator,
    deltas: &[ConversationDelta],
) {
    for delta in deltas {
        apply_conversation_delta_mutable(accumulator, delta);
    }
}
