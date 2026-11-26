//! Port of `packages/shared/src/zcode-protocol-v4/coalesce.ts`: the coalesce pure functions, the
//! merge rules of the CLI flush buffer.
//!
//! Semantic requirement: `coalesce(deltas)` is equivalent to delivering one by one: after two
//! delivery profiles process the same event sequence, the final states must be byte-for-byte
//! identical. No merge may change the final state after apply.
//!
//! Rules (a closed set):
//!   1. adjacent `row.delta` with the same (rowId, path): `append` is concatenated;
//!   2. adjacent `state.updated`: the patch keys are merged shallowly (replacing as a whole
//!      inside a key is safe);
//!   3. a `row.delta` followed by a `row.upserted` of the same rowId: the former is dropped (the
//!      whole-row replacement implies every append);
//!   4. `row.removed` is a barrier no rule may cross;
//!   5. the split of an over-limit frame is not in this function (it is framing of the channel
//!      layer, section 3.2);
//!   6. `workflowRun.updated` of the same runId merges into the **earliest** one (see
//!      [`merge_workflow_run_update`] below).
//!
//! Differences from the TypeScript: the functions take slices and return new vectors; the
//! shallow merge of two state patches (`{ ...last.patch, ...delta.patch }`) is
//! [`merge_state_patches`], a field-wise "later key wins" over the typed patch.

use std::collections::HashMap;

use super::delta::{ConversationDelta, StatePatch, WorkflowRunUpdatedDelta};
use super::workflow_runs_delta::{
    WorkflowRunWireBounds, merge_workflow_run_updates, workflow_run_update_within_wire_bounds,
};

fn is_barrier(delta: &ConversationDelta) -> bool {
    matches!(delta, ConversationDelta::RowRemoved(_))
}

/// The barrier of rule 6: where `workflowRuns` is replaced as a whole key (a `state.updated`
/// carrying that key), and the `workflowRun.removed` of **the same run**. The other ops and the
/// deltas of this run act on disjoint states and commute: row ops do not touch the state keys,
/// the deltas of other runs do not touch this run, and a `state.updated` without workflowRuns
/// does not touch this key.
fn is_workflow_run_barrier(delta: &ConversationDelta, run_id: &str) -> bool {
    match delta {
        ConversationDelta::StateUpdated(update) => update.patch.workflow_runs.is_some(),
        ConversationDelta::WorkflowRunRemoved(removed) => removed.run_id == run_id,
        _ => false,
    }
}

/// Rule 6: merges a `workflowRun.updated` into the **last** delta of the same runId in the
/// window.
///
/// Why look backwards instead of only at the neighbour: a wide fan-out run produces one delta
/// per engine event, and in the window they are separated by other runs and row operations;
/// merging only the adjacent ones merges none.
///
/// Why the target is the **last** one and not an earlier one: when every merge succeeds, at
/// most one delta of the same run remains after a barrier (each new one was merged in), and then
/// "earliest" and "last" are the same op, the merge result still sits at the earliest position,
/// and the birth order of `runs[]` is preserved. When a merge is refused, two stay in the
/// window, and merging into the **earlier** one then would make the later upsert jump to
/// **before** the deletion in between: a key deleted and then added would vanish.
///
/// The merged op sits at the earlier position yet carries the later revision, so the container
/// revision of apply takes the max (see `apply_workflow_run_updated`). A merge **cannot
/// assemble** a complete header, so it never turns two no-ops on an unknown run into a birth
/// out of nothing (see `is_complete_workflow_run_header`).
///
/// A merged payload **beyond the wire bounds** is not merged (the two ops stay as they are, and
/// the final state of one-by-one delivery is unchanged): room-making broke "the distinct keys
/// deleted in a window are at most the table bound", and a frame beyond the bound is dropped as
/// a whole. The reason is in `workflow_run_update_within_wire_bounds`.
///
/// Returns true when it was merged (the caller no longer pushes).
fn merge_workflow_run_update(
    result: &mut [ConversationDelta],
    delta: &WorkflowRunUpdatedDelta,
    bounds: Option<WorkflowRunWireBounds>,
) -> bool {
    let mut target: Option<usize> = None;
    for index in (0..result.len()).rev() {
        let prev = &result[index];
        if is_workflow_run_barrier(prev, &delta.run_id) {
            break;
        }
        if let ConversationDelta::WorkflowRunUpdated(updated) = prev
            && updated.run_id == delta.run_id
        {
            target = Some(index);
            break;
        }
    }
    let Some(target) = target else {
        return false;
    };
    let ConversationDelta::WorkflowRunUpdated(earlier) = &result[target] else {
        return false;
    };
    let merged = merge_workflow_run_updates(earlier, delta);
    // On refusal **do not try an earlier one**: that is exactly the walk across the deletion in
    // between that is described above.
    if !workflow_run_update_within_wire_bounds(&merged, bounds) {
        return false;
    }
    result[target] = ConversationDelta::WorkflowRunUpdated(Box::new(merged));
    true
}

/// `{ ...earlier, ...later }` over the typed patch: every key present in `later` replaces the
/// one of `earlier` as a whole (never a deep merge); a key only `earlier` has is kept. The
/// merged patch writes its keys in the schema order (the struct order), which is the order the
/// receiving side's parse produces anyway.
fn merge_state_patches(earlier: StatePatch, later: &StatePatch) -> StatePatch {
    StatePatch {
        runtime_initialization: later
            .runtime_initialization
            .clone()
            .or(earlier.runtime_initialization),
        revision: later.revision.or(earlier.revision),
        control: later.control.clone().or(earlier.control),
        shared_context_import: later
            .shared_context_import
            .clone()
            .or(earlier.shared_context_import),
        availability: later.availability.clone().or(earlier.availability),
        input_routing: later.input_routing.clone().or(earlier.input_routing),
        meta: later.meta.clone().or(earlier.meta),
        config: later.config.clone().or(earlier.config),
        model_transition: later.model_transition.clone().or(earlier.model_transition),
        usage: later.usage.clone().or(earlier.usage),
        queue: later.queue.clone().or(earlier.queue),
        pending_interactions: later
            .pending_interactions
            .clone()
            .or(earlier.pending_interactions),
        pending_commands: later.pending_commands.clone().or(earlier.pending_commands),
        background_works: later.background_works.clone().or(earlier.background_works),
        subagents: later.subagents.clone().or(earlier.subagents),
        workflow_runs: later.workflow_runs.clone().or(earlier.workflow_runs),
        goal: later.goal.clone().or(earlier.goal),
        plan: later.plan.clone().or(earlier.plan),
        workspace_hook_admission: later
            .workspace_hook_admission
            .clone()
            .or(earlier.workspace_hook_admission),
    }
}

/// A step of the backward walk of rule 3.
enum Walk {
    /// Stop walking.
    Stop,
    /// Drop the delta at this index and keep walking.
    Drop,
    /// Keep the delta and keep walking.
    Keep,
}

/// A semantics-preserving merge of the delta sequence of one flush window.
/// Input and output are both in authoritative log order; a pure function, the input is not
/// modified.
///
/// `bounds` is an injection point for tests only (the default is the real bound): the branch of
/// rule 6 that refuses a merge needs thousands of events to reach under the bound of 1024, and
/// it is exactly where the law "merging equals applying in sequence" breaks most easily.
pub fn coalesce_conversation_deltas(
    deltas: &[ConversationDelta],
    bounds: Option<WorkflowRunWireBounds>,
) -> Vec<ConversationDelta> {
    let mut result: Vec<ConversationDelta> = Vec::new();

    for delta in deltas {
        // Rule 3: a row.upserted swallows the earlier row.delta of the same rowId. It walks back
        // only to the nearest barrier (rule 4), and not past the previous upserted/appended of
        // the same rowId: crossing it would swallow the appends of "the previous generation of
        // the row" and change the final state.
        if let ConversationDelta::RowUpserted(upserted) = delta {
            let row_id = upserted.row.base().row_id;
            let mut index = result.len();
            while index > 0 {
                index -= 1;
                let step = match &result[index] {
                    prev if is_barrier(prev) => Walk::Stop,
                    ConversationDelta::RowDelta(row_delta) if row_delta.row_id == row_id => {
                        Walk::Drop
                    }
                    ConversationDelta::RowUpserted(prev) if prev.row.base().row_id == row_id => {
                        Walk::Stop
                    }
                    ConversationDelta::RowAppended(prev) if prev.row.base().row_id == row_id => {
                        Walk::Stop
                    }
                    _ => Walk::Keep,
                };
                match step {
                    Walk::Stop => break,
                    Walk::Drop => {
                        result.remove(index);
                    }
                    Walk::Keep => {}
                }
            }
        }

        // Rule 6: an eviction swallows all earlier deltas of that run (birth + eviction in the
        // same window = the client never saw this run, equivalent to the final state of
        // one-by-one delivery). The walk back likewise goes only to the nearest barrier.
        if let ConversationDelta::WorkflowRunRemoved(removed) = delta {
            let mut index = result.len();
            while index > 0 {
                index -= 1;
                if is_workflow_run_barrier(&result[index], &removed.run_id) {
                    break;
                }
                if let ConversationDelta::WorkflowRunUpdated(updated) = &result[index]
                    && updated.run_id == removed.run_id
                {
                    result.remove(index);
                }
            }
        }

        if let ConversationDelta::WorkflowRunUpdated(updated) = delta
            && merge_workflow_run_update(&mut result, updated, bounds)
        {
            continue;
        }

        // Rule 1: adjacent `row.delta` with the same (rowId, path) are concatenated.
        if let ConversationDelta::RowDelta(row_delta) = delta
            && let Some(ConversationDelta::RowDelta(last)) = result.last_mut()
            && last.row_id == row_delta.row_id
            && last.path == row_delta.path
        {
            last.append.push_str(&row_delta.append);
            continue;
        }

        // Rule 2: adjacent `state.updated` merge shallowly (the later keys override the earlier
        // ones; replacing as a whole inside a key makes it safe).
        if let ConversationDelta::StateUpdated(update) = delta
            && let Some(ConversationDelta::StateUpdated(last)) = result.last_mut()
        {
            last.patch = merge_state_patches(std::mem::take(&mut last.patch), &update.patch);
            continue;
        }

        // Adjacent `row.upserted` of the same rowId: keep the last one (the transitivity of
        // whole-row replacement).
        if let ConversationDelta::RowUpserted(upserted) = delta
            && let Some(ConversationDelta::RowUpserted(last)) = result.last()
            && last.row.base().row_id == upserted.row.base().row_id
        {
            let last_index = result.len() - 1;
            result[last_index] = delta.clone();
            continue;
        }

        result.push(delta.clone());
    }

    result
}

/// A conflation helper (common to the latest-state topics such as sessions-index): keeps only
/// the last update of each object by key. Order-preserving: the kept items are output in the
/// relative order of their "last occurrence".
pub fn conflate_by_key<T: Clone>(items: &[T], key_of: impl Fn(&T) -> String) -> Vec<T> {
    let keys: Vec<String> = items.iter().map(&key_of).collect();
    let mut last_index_by_key: HashMap<&str, usize> = HashMap::new();
    for (index, key) in keys.iter().enumerate() {
        last_index_by_key.insert(key.as_str(), index);
    }
    items
        .iter()
        .enumerate()
        .filter(|(index, _)| last_index_by_key.get(keys[*index].as_str()) == Some(index))
        .map(|(_, item)| item.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::zcode_protocol_v4::apply::apply_conversation_deltas;
    use crate::zcode_protocol_v4::snapshot::ConversationSnapshot;

    fn make_assistant_row(row_id: u64, text: &str) -> Value {
        json!({
            "rowId": row_id, "turnId": "turn-1", "createdAt": 1000, "createdAtSeq": row_id,
            "kind": "assistantText", "text": text, "state": "streaming"
        })
    }

    fn make_tool_row(row_id: u64) -> Value {
        json!({
            "rowId": row_id, "turnId": "turn-1", "createdAt": 1000, "createdAtSeq": row_id,
            "kind": "toolCall", "toolCallId": format!("tc-{row_id}"), "toolName": "Read",
            "status": "inputStreaming", "inputText": ""
        })
    }

    fn with(mut value: Value, key: &str, replacement: Value) -> Value {
        value[key] = replacement;
        value
    }

    fn make_snapshot() -> ConversationSnapshot {
        let value = json!({
            "protocolVersion": 1, "sessionId": "s-1", "logEpoch": "epoch-1", "seq": 0,
            "revision": 0,
            "control": {
                "phase": "running", "sessionEnded": false, "canStop": true,
                "stopState": "stoppable", "stopTargetKind": "assistant",
                "activeWorks": [{"kind": "primaryTurn", "startedAt": 1000}],
                "lastError": null, "apiRetry": null
            },
            "availability": {
                "fork": {"allowed": true},
                "compact": {"allowed": false, "reasonCode": "guard.manualCompact"},
                "switchModelConfig": {"allowed": true},
                "setFollowupMode": {"allowed": true},
                "queueEdit": {"allowed": true},
                "sendQueuedNow": {
                    "allowed": false, "reasonCode": "guard.sendQueuedNowStopsBeforeDrain"
                },
                "pauseGoal": {"allowed": false, "reasonCode": "guard.noGoal"},
                "resumeGoal": {
                    "allowed": false, "reasonCode": "guard.stopPausesActiveGoalTarget"
                }
            },
            "inputRouting": {"mode": "enqueue"},
            "meta": {"title": "", "titleSource": "default"},
            "config": {
                "provider": "glm", "model": "glm-5", "thought": "medium",
                "thoughtLevels": ["medium", "high", "max"], "followupMode": "queue",
                "mode": "build"
            },
            "modelTransition": null,
            "usage": {
                "contextWindow": {
                    "usedTokens": 100, "maxTokens": 200000, "autoCompactThresholdTokens": null
                },
                "cumulative": {
                    "inputTokens": 1, "outputTokens": 2, "cacheReadTokens": 0,
                    "cacheWriteTokens": 0
                }
            },
            "queue": {"items": [], "autoDrain": true},
            "pendingInteractions": [], "pendingCommands": [], "backgroundWorks": [],
            "workspaceHookAdmission": null, "goal": null, "plan": null,
            "rows": {"window": [], "totalCount": 0, "firstRowId": null}
        });
        zc_schema::typed::from_value(value).expect("a valid snapshot")
    }

    fn deltas_of(values: Vec<Value>) -> Vec<ConversationDelta> {
        values
            .into_iter()
            .map(|value| zc_schema::typed::from_value(value).expect("a valid delta"))
            .collect()
    }

    fn ops(deltas: &[ConversationDelta]) -> Vec<&'static str> {
        deltas
            .iter()
            .map(|delta| match delta {
                ConversationDelta::RowAppended(_) => "row.appended",
                ConversationDelta::RowUpserted(_) => "row.upserted",
                ConversationDelta::RowRemoved(_) => "row.removed",
                ConversationDelta::RowDelta(_) => "row.delta",
                ConversationDelta::StateUpdated(_) => "state.updated",
                ConversationDelta::PluginUiResourceUpdated(_) => "pluginUi.resourceUpdated",
                ConversationDelta::PluginUiResourceListChanged(_) => "pluginUi.resourceListChanged",
                ConversationDelta::PluginUiInstanceClosed(_) => "pluginUi.instanceClosed",
                ConversationDelta::PluginUiAppToolCall(_) => "pluginUi.appToolCall",
                ConversationDelta::WorkflowRunUpdated(_) => "workflowRun.updated",
                ConversationDelta::WorkflowRunRemoved(_) => "workflowRun.removed",
            })
            .collect()
    }

    fn to_json(deltas: &[ConversationDelta]) -> Value {
        serde_json::to_value(deltas).expect("deltas serialize")
    }

    /// The semantics-preserving judge: the final state of apply after coalesce must be
    /// byte-for-byte identical to applying one by one.
    fn expect_semantics_preserved(deltas: &[ConversationDelta]) {
        let base = make_snapshot();
        let direct = apply_conversation_deltas(&base, deltas);
        let coalesced =
            apply_conversation_deltas(&base, &coalesce_conversation_deltas(deltas, None));
        assert_eq!(coalesced, direct);
        // Rule 6 lets a later op merge into an earlier position, so the key order is no longer
        // "naturally the same on both paths": the law needs byte equality, not just deep equality.
        assert_eq!(
            serde_json::to_string(&coalesced.workflow_runs).ok(),
            serde_json::to_string(&direct.workflow_runs).ok()
        );
    }

    /// The birth delta of a run: one complete header, from which the client can build a table.
    fn make_run_birth(run_id: &str, revision: u64) -> Value {
        json!({
            "op": "workflowRun.updated", "runId": run_id, "revision": revision,
            "run": {
                "runId": run_id, "status": "running",
                "usage": {"spentTokens": 0, "nodesUsed": 0}, "lastEventSequence": 0
            }
        })
    }

    /// A delta of one node phase advance (the usual shape of an engine event on the wire).
    fn make_node_phase(run_id: &str, revision: u64, ordinal: u64, phase: &str) -> Value {
        json!({
            "op": "workflowRun.updated", "runId": run_id, "revision": revision,
            "run": {"lastEventSequence": revision},
            "nodes": [{"siteId": "ask#1", "ordinal": ordinal, "phase": phase}]
        })
    }

    #[test]
    fn merges_adjacent_row_deltas_with_the_same_row_and_path() {
        let deltas = deltas_of(vec![
            json!({"op": "row.appended", "row": make_assistant_row(1, "")}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "\u{4f60}\u{597d}"}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "\u{ff0c}\u{4e16}\u{754c}"}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "\u{ff01}"}),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        assert_eq!(result.len(), 2);
        assert_eq!(
            to_json(&result)[1],
            json!({
                "op": "row.delta", "rowId": 1, "path": "text",
                "append": "\u{4f60}\u{597d}\u{ff0c}\u{4e16}\u{754c}\u{ff01}"
            })
        );
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn does_not_merge_row_deltas_across_rows_or_paths() {
        let deltas = deltas_of(vec![
            json!({"op": "row.appended", "row": make_assistant_row(1, "")}),
            json!({"op": "row.appended", "row": make_tool_row(2)}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "a"}),
            json!({"op": "row.delta", "rowId": 2, "path": "inputText", "append": "{"}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "b"}),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        // Not adjacent, not merged (order before compression ratio).
        let count = ops(&result)
            .into_iter()
            .filter(|op| *op == "row.delta")
            .count();
        assert_eq!(count, 3);
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn shallow_merges_adjacent_state_patches_later_key_wins() {
        let deltas = deltas_of(vec![
            json!({"op": "state.updated", "patch": {"revision": 1, "inputRouting": {"mode": "enqueue"}}}),
            json!({"op": "state.updated", "patch": {"revision": 2, "queue": {"items": [], "autoDrain": false}}}),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        assert_eq!(result.len(), 1);
        assert_eq!(
            to_json(&result)[0],
            json!({
                "op": "state.updated",
                "patch": {
                    "revision": 2, "inputRouting": {"mode": "enqueue"},
                    "queue": {"items": [], "autoDrain": false}
                }
            })
        );
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn a_null_patch_key_overrides_an_earlier_value() {
        let deltas = deltas_of(vec![
            json!({"op": "state.updated", "patch": {"revision": 1, "goal": null}}),
            json!({"op": "state.updated", "patch": {"revision": 2, "plan": null}}),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        assert_eq!(result.len(), 1);
        assert_eq!(
            to_json(&result)[0],
            json!({"op": "state.updated", "patch": {"revision": 2, "goal": null, "plan": null}})
        );
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn row_upserted_swallows_the_preceding_row_deltas_of_the_same_row() {
        let final_row = with(
            with(
                make_assistant_row(1, "\u{5b8c}\u{6574}\u{6587}\u{672c}"),
                "state",
                json!("complete"),
            ),
            "kind",
            json!("assistantText"),
        );
        let deltas = deltas_of(vec![
            json!({"op": "row.appended", "row": make_assistant_row(1, "")}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "\u{5b8c}\u{6574}"}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "\u{6587}\u{672c}"}),
            json!({"op": "row.upserted", "row": final_row}),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        assert_eq!(
            to_json(&result),
            json!([
                {"op": "row.appended", "row": make_assistant_row(1, "")},
                {"op": "row.upserted", "row": final_row}
            ])
        );
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn row_upserted_does_not_swallow_deltas_of_the_previous_generation() {
        // Row 1 streams a part, is replaced whole, streams again, is replaced again: the second
        // upserted may swallow only the second delta, never cross the first upserted.
        let generation_one = with(
            make_assistant_row(1, "\u{7b2c}\u{4e00}\u{4ee3}"),
            "state",
            json!("streaming"),
        );
        let generation_two = with(
            make_assistant_row(1, "\u{7b2c}\u{4e8c}\u{4ee3}"),
            "state",
            json!("complete"),
        );
        let deltas = deltas_of(vec![
            json!({"op": "row.appended", "row": make_assistant_row(1, "")}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "x"}),
            json!({"op": "row.upserted", "row": generation_one}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "y"}),
            json!({"op": "row.upserted", "row": generation_two}),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        // Each upserted swallows the delta behind its own generation and stops at the previous
        // appended / upserted; the two adjacent upserts then collapse into the last one.
        assert_eq!(
            to_json(&result),
            json!([
                {"op": "row.appended", "row": make_assistant_row(1, "")},
                {"op": "row.upserted", "row": generation_two}
            ])
        );
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn row_removed_is_a_barrier_no_rule_crosses() {
        let deltas = deltas_of(vec![
            json!({"op": "row.appended", "row": make_assistant_row(1, "")}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "\u{65e7}"}),
            json!({"op": "row.removed", "fromRowId": 1}),
            json!({"op": "row.appended", "row": make_assistant_row(2, "")}),
            json!({"op": "row.delta", "rowId": 2, "path": "text", "append": "\u{65b0}"}),
            json!({"op": "row.upserted", "row": with(make_assistant_row(2, "\u{65b0}"), "state", json!("complete"))}),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        // The barrier stays; a delta before the barrier is not swallowed by an upserted behind
        // it.
        assert!(ops(&result).contains(&"row.removed"));
        let kept = result.iter().any(|delta| {
            matches!(delta, ConversationDelta::RowDelta(row_delta) if row_delta.row_id == 1)
        });
        assert!(kept);
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn keeps_only_the_last_of_adjacent_row_upserts_of_the_same_row() {
        let first = with(make_assistant_row(1, "a"), "state", json!("streaming"));
        let second = with(make_assistant_row(1, "ab"), "state", json!("complete"));
        let deltas = deltas_of(vec![
            json!({"op": "row.appended", "row": make_assistant_row(1, "")}),
            json!({"op": "row.upserted", "row": first}),
            json!({"op": "row.upserted", "row": second}),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        assert_eq!(
            to_json(&result),
            json!([
                {"op": "row.appended", "row": make_assistant_row(1, "")},
                {"op": "row.upserted", "row": second}
            ])
        );
        expect_semantics_preserved(&deltas);
    }

    // Rule 6: the workflowRun.updated of one run merge into the earliest delta of the window.
    // A wide fan-out run produces one delta per engine event; in the window they are separated
    // by other runs and row operations; merging only the adjacent ones merges none, while the
    // frame bound of 500 ops per subscriber is exactly what these deltas fill up.
    #[test]
    fn rule_6_collapses_the_deltas_of_one_run_into_one_op() {
        let mut values = vec![make_run_birth("dwfrun-1", 1)];
        for index in 0..30u64 {
            let phase = if index % 2 == 0 {
                "executing"
            } else {
                "queued"
            };
            values.push(make_node_phase("dwfrun-1", index + 2, 1, phase));
        }
        let deltas = deltas_of(values);
        let result = coalesce_conversation_deltas(&deltas, None);
        assert_eq!(result.len(), 1);
        match &result[0] {
            ConversationDelta::WorkflowRunUpdated(updated) => assert_eq!(updated.revision, 31),
            other => panic!("expected a workflowRun.updated, got {other:?}"),
        }
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn rule_6_collapses_two_interleaved_runs_separately() {
        let deltas = deltas_of(vec![
            make_run_birth("dwfrun-1", 1),
            json!({"op": "row.appended", "row": make_assistant_row(1, "")}),
            make_run_birth("dwfrun-2", 2),
            make_node_phase("dwfrun-1", 3, 1, "queued"),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "\u{5206}\u{6790}\u{4e2d}"}),
            make_node_phase("dwfrun-2", 4, 1, "queued"),
            json!({"op": "state.updated", "patch": {"revision": 7}}),
            make_node_phase("dwfrun-1", 5, 2, "queued"),
            make_node_phase("dwfrun-2", 6, 1, "dispatched"),
            make_node_phase("dwfrun-1", 7, 1, "dispatched"),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        let per_run: Vec<String> = result
            .iter()
            .filter_map(|delta| match delta {
                ConversationDelta::WorkflowRunUpdated(updated) => Some(updated.run_id.clone()),
                _ => None,
            })
            .collect();
        // The birth order is kept: the merge lands on the **earliest** one, so the order of
        // `runs[]` equals one-by-one delivery.
        assert_eq!(per_run, ["dwfrun-1", "dwfrun-2"]);
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn rule_6_header_keys_and_cleared_cancel_each_other() {
        let deltas = deltas_of(vec![
            make_run_birth("dwfrun-1", 1),
            json!({
                "op": "workflowRun.updated", "runId": "dwfrun-1", "revision": 2,
                "run": {
                    "pendingQuestions": [{"qid": "q-1", "question": "\u{95e8}\u{574f}\u{4e86}\u{5417}\u{ff1f}"}],
                    "resultPreview": "\u{8349}\u{7a3f}"
                }
            }),
            // The later one clears pendingQuestions to absent and gives resultPreview a new
            // value.
            json!({
                "op": "workflowRun.updated", "runId": "dwfrun-1", "revision": 3,
                "run": {"resultPreview": "\u{5b9a}\u{7a3f}"}, "cleared": ["pendingQuestions"]
            }),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        assert_eq!(result.len(), 1);
        let ConversationDelta::WorkflowRunUpdated(merged) = &result[0] else {
            panic!("should merge into one workflowRun.updated");
        };
        let run = merged.run.as_ref().expect("a header patch");
        assert_eq!(run.pending_questions, None);
        assert_eq!(run.result_preview.as_deref(), Some("\u{5b9a}\u{7a3f}"));
        assert_eq!(
            serde_json::to_value(&merged.cleared).ok(),
            Some(json!(["pendingQuestions"]))
        );
        expect_semantics_preserved(&deltas);

        // The reverse: clear first then set, the key returns to run and no longer stays in
        // cleared.
        let reversed = deltas_of(vec![
            make_run_birth("dwfrun-1", 1),
            json!({"op": "workflowRun.updated", "runId": "dwfrun-1", "revision": 2, "cleared": ["pendingQuestions"]}),
            json!({
                "op": "workflowRun.updated", "runId": "dwfrun-1", "revision": 3,
                "run": {"pendingQuestions": [{"qid": "q-2", "question": "\u{6362}\u{4e00}\u{7248}\u{ff1f}"}]}
            }),
        ]);
        let merged_reversed = coalesce_conversation_deltas(&reversed, None);
        let ConversationDelta::WorkflowRunUpdated(merged) = &merged_reversed[0] else {
            panic!("should merge into one delta");
        };
        assert_eq!(merged.cleared, None);
        let questions = merged
            .run
            .as_ref()
            .and_then(|run| run.pending_questions.as_ref());
        assert_eq!(questions.map(Vec::len), Some(1));
        expect_semantics_preserved(&reversed);
    }

    #[test]
    fn rule_6_barrier_a_whole_key_state_update_is_not_crossed() {
        let deltas = deltas_of(vec![
            make_run_birth("dwfrun-1", 1),
            make_node_phase("dwfrun-1", 2, 1, "queued"),
            // A whole-key resend (the fallback of diff): the deltas after it act on a brand new
            // table.
            json!({
                "op": "state.updated",
                "patch": {"workflowRuns": {"revision": 3, "runs": [{
                    "runId": "dwfrun-1", "status": "running",
                    "usage": {"spentTokens": 0, "nodesUsed": 0},
                    "actors": [], "nodes": [], "lastEventSequence": 3
                }]}}
            }),
            make_node_phase("dwfrun-1", 4, 9, "queued"),
            make_node_phase("dwfrun-1", 5, 9, "dispatched"),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        // Each side of the barrier collapses into one, the barrier itself stays in the middle.
        assert_eq!(
            ops(&result),
            [
                "workflowRun.updated",
                "state.updated",
                "workflowRun.updated"
            ]
        );
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn rule_6_barrier_a_removal_swallows_earlier_deltas_of_the_same_run() {
        let deltas = deltas_of(vec![
            make_run_birth("dwfrun-1", 1),
            make_run_birth("dwfrun-2", 2),
            make_node_phase("dwfrun-1", 3, 1, "queued"),
            make_node_phase("dwfrun-2", 4, 1, "queued"),
            json!({"op": "workflowRun.removed", "runId": "dwfrun-1", "revision": 5}),
            make_node_phase("dwfrun-2", 6, 1, "dispatched"),
        ]);
        let result = coalesce_conversation_deltas(&deltas, None);
        assert_eq!(ops(&result), ["workflowRun.updated", "workflowRun.removed"]);
        match &result[0] {
            ConversationDelta::WorkflowRunUpdated(updated) => {
                assert_eq!(updated.run_id, "dwfrun-2");
                assert_eq!(updated.revision, 6);
            }
            other => panic!("expected a workflowRun.updated, got {other:?}"),
        }
        expect_semantics_preserved(&deltas);

        // The run comes back after the eviction (a late event): the new delta is neither
        // swallowed nor merged with the ones before the barrier.
        let mut revived = deltas.clone();
        revived.extend(deltas_of(vec![make_run_birth("dwfrun-1", 7)]));
        assert_eq!(
            ops(&coalesce_conversation_deltas(&revived, None)),
            [
                "workflowRun.updated",
                "workflowRun.removed",
                "workflowRun.updated"
            ]
        );
        expect_semantics_preserved(&revived);
    }

    #[test]
    fn rule_6_the_container_revision_keeps_the_highest_mark() {
        let deltas = deltas_of(vec![
            make_run_birth("dwfrun-1", 1),
            make_run_birth("dwfrun-2", 2),
            // The last one belongs to dwfrun-1 and is moved to the first one's position by the
            // merge: the max of apply closes it.
            make_node_phase("dwfrun-1", 9, 1, "settled"),
        ]);
        let coalesced = apply_conversation_deltas(
            &make_snapshot(),
            &coalesce_conversation_deltas(&deltas, None),
        );
        assert_eq!(coalesced.workflow_runs.map(|state| state.revision), Some(9));
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn rule_6_refuses_a_merge_beyond_the_wire_bounds() {
        // Two deltas each deleting a different node: merged they delete two, over a bound of 1.
        let deltas = deltas_of(vec![
            make_run_birth("dwfrun-1", 1),
            json!({
                "op": "workflowRun.updated", "runId": "dwfrun-1", "revision": 2,
                "removedNodes": [{"siteId": "ask#1", "ordinal": 1}]
            }),
            json!({
                "op": "workflowRun.updated", "runId": "dwfrun-1", "revision": 3,
                "removedNodes": [{"siteId": "ask#1", "ordinal": 2}]
            }),
        ]);
        let bounds = WorkflowRunWireBounds {
            max_actors: 1,
            max_nodes: 1,
        };
        let result = coalesce_conversation_deltas(&deltas, Some(bounds));
        assert_eq!(result.len(), 2);
        // The refused one is not merged into an earlier delta: the second stays separate.
        let direct = apply_conversation_deltas(&make_snapshot(), &deltas);
        let coalesced = apply_conversation_deltas(&make_snapshot(), &result);
        assert_eq!(coalesced, direct);
    }

    #[test]
    fn preserves_semantics_on_a_mixed_long_sequence() {
        let tool_done = with(
            with(
                with(make_tool_row(2), "status", json!("success")),
                "inputText",
                json!("{\"path\":\"a.ts\"}"),
            ),
            "output",
            json!({"text": "ok"}),
        );
        let deltas = deltas_of(vec![
            json!({"op": "row.appended", "row": make_assistant_row(1, "")}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "\u{5206}\u{6790}\u{4e2d}"}),
            json!({"op": "state.updated", "patch": {"revision": 1}}),
            json!({"op": "row.appended", "row": make_tool_row(2)}),
            json!({"op": "row.delta", "rowId": 2, "path": "inputText", "append": "{\"path\":"}),
            json!({"op": "row.delta", "rowId": 2, "path": "inputText", "append": "\"a.ts\"}"}),
            json!({"op": "row.upserted", "row": tool_done}),
            json!({"op": "state.updated", "patch": {"revision": 2}}),
            json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "\u{2026}\u{2026}\u{5b8c}\u{6210}"}),
            json!({"op": "row.upserted", "row": with(
                make_assistant_row(1, "\u{5206}\u{6790}\u{4e2d}\u{2026}\u{2026}\u{5b8c}\u{6210}"),
                "state",
                json!("complete")
            )}),
            json!({"op": "state.updated", "patch": {"revision": 3}}),
        ]);
        expect_semantics_preserved(&deltas);
    }

    #[test]
    fn conflation_keeps_only_the_latest_item_per_key_in_last_occurrence_order() {
        let items = [("a", 1), ("b", 1), ("a", 2), ("c", 1), ("b", 2)];
        let kept = conflate_by_key(&items, |item| item.0.to_string());
        assert_eq!(kept, [("a", 2), ("c", 1), ("b", 2)]);
    }
}
