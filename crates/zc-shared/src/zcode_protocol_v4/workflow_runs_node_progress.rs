//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-node-progress.ts`: the **task
//! and progress readings** of one ask: the instructionsHead of node-queued plus the three
//! counters of node-progress.
//!
//! It lives outside the main reducer file for the same reason as workflow-runs-phases.ts: the
//! main file's max-lines gate.
//!
//! These keys answer what the phase cannot: an ask can sit in `executing` for ten minutes, and
//! the phase alone cannot tell "doing a long job" from "already dead". `turn` / `toolCalls` /
//! `lastTool` are that dividing line, and `instructionsHead` answers "what this subagent was
//! sent to do".
//!
//! Two structural facts that are easy to trip over:
//!   1. The reduction **rebuilds** the node object on every `node-*` event (only kind / actor
//!      ref / phaseName are carried forward from previousNode). So these four keys must be
//!      carried explicitly, or the next lifecycle event after `node-progress` wipes the readings
//!      that just landed.
//!   2. An ask has two **birth** events: `node-queued`, and the `node-settled { cached: true }`
//!      sent directly on a replay hit (that node has no queued; it is the birth event, word for
//!      word the same precedent as phaseName in the main file). The same site instance queued
//!      again in a resume is a brand-new ask whose turns count from 1 again; a cache-hit
//!      settlement never ran at all. So **birth events clear** the three counters of the previous
//!      life instead of inheriting them: inheriting would show "turn 9, 40 tool calls" on a node
//!      that did not take a single step in this life, exactly the illusion these readings exist
//!      to rule out.

use serde_json::{Map, Value};
use zc_json::utf16;

use super::workflow_runs::{
    WORKFLOW_RUNS_LIMITS, WorkflowRunNode, WorkflowRunNodeLastTool, WorkflowRunState,
};
use super::workflow_runs_entries::WorkflowInstanceRef;

/// The task and progress readings of one ask, the four keys this module is responsible for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeProgressFields {
    /// The head of the instructions.
    pub instructions_head: Option<String>,
    /// The current turn.
    pub turn: Option<u64>,
    /// The tool call count.
    pub tool_calls: Option<u64>,
    /// The last tool.
    pub last_tool: Option<WorkflowRunNodeLastTool>,
}

/// The values of these four keys on a lifecycle event (`node-queued` ... `node-settled`).
///
/// The three counters are only carried forward (written by [`reduce_node_progress`]) and
/// **cleared on the two birth events**, see point 2 of the file header. `instructionsHead` only
/// arrives on the `node-queued` payload (the instructions at that moment are the author's text;
/// the engine's trailer is appended later by the driver), and is carried forward on the other
/// events.
///
/// The task summary and the three counters deliberately **do not agree** on a cache-hit
/// settlement: the completion cache hits by input hash, so that ask's instructions are word for
/// word those of the previous life and the inherited summary says the same thing, while the
/// counters describe an execution that **did not happen in this life**. A re-queue trusts only
/// the new payload, even for the summary: it is a new instruction that may have been revised.
pub fn carry_node_progress(
    event_type: &str,
    payload: &Map<String, Value>,
    previous_node: Option<&WorkflowRunNode>,
) -> NodeProgressFields {
    let requeued = event_type == "node-queued";
    let born = requeued
        || (event_type == "node-settled" && payload.get("cached") == Some(&Value::Bool(true)));
    let carried = if born { None } else { previous_node };
    let head = bounded_text(
        payload.get("instructionsHead"),
        WORKFLOW_RUNS_LIMITS.max_instructions_head_length,
    );
    let instructions_head = if requeued {
        head
    } else {
        head.or_else(|| previous_node.and_then(|node| node.instructions_head.clone()))
    };
    NodeProgressFields {
        instructions_head,
        turn: carried.and_then(|node| node.turn),
        tool_calls: carried.and_then(|node| node.tool_calls),
        last_tool: carried.and_then(|node| node.last_tool.clone()),
    }
}

/// The reduction of `node-progress`: the readings of one parsed turn land on the node **already
/// in the table**.
///
/// **Only these three keys change**: no phase change, no step count, no actor status: a parsed
/// turn is not a lifecycle transition, the phase is still decided by `node-executing` /
/// `node-waiting` and friends. An instance not in the table (refused at the bound, or progress
/// arriving before its `node-queued`) is ignored entirely and gets no entry, the same family as
/// the other node events for unknown instances.
///
/// A single field that cannot be read **keeps the known value** instead of being wiped: an event
/// reporting only toolCalls must not make the turn count disappear. Writing is **last writer
/// wins**, not a max (unlike `phases[].rounds`), for the reason of point 2 of the file header.
pub fn reduce_node_progress(
    mut run: WorkflowRunState,
    reference: &WorkflowInstanceRef,
    payload: &Map<String, Value>,
) -> WorkflowRunState {
    let Some(node) = run
        .nodes
        .iter_mut()
        .find(|node| node.site_id == reference.site_id && node.ordinal == reference.ordinal)
    else {
        return run;
    };
    if let Some(turn) = read_positive_int(payload.get("turn")) {
        node.turn = Some(turn);
    }
    if let Some(tool_calls) = read_non_negative_int(payload.get("toolCalls")) {
        node.tool_calls = Some(tool_calls);
    }
    if let Some(last_tool) = read_last_tool(payload.get("lastTool")) {
        node.last_tool = Some(last_tool);
    }
    run
}

/// `Number.isInteger(value)` for a JSON number, as a `u64` when non-negative.
fn integer(value: Option<&Value>) -> Option<u64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number.fract() == 0.0 && number >= 0.0).then_some(number as u64)
}

/// A turn is a positive integer counted from 1: there is no "turn 0", and 0 / fractions / NaN
/// all count as unreadable.
fn read_positive_int(value: Option<&Value>) -> Option<u64> {
    integer(value).filter(|turn| *turn > 0)
}

/// The tool call count may be 0: "no tool called yet" is a fact, not an absence.
fn read_non_negative_int(value: Option<&Value>) -> Option<u64> {
    integer(value)
}

/// The tool name is the reason this record exists; without it nothing lands (a lastTool with
/// only a target says nothing).
fn read_last_tool(value: Option<&Value>) -> Option<WorkflowRunNodeLastTool> {
    let Some(Value::Object(record)) = value else {
        return None;
    };
    let name = bounded_text(
        record.get("name"),
        WORKFLOW_RUNS_LIMITS.max_last_tool_name_length,
    )?;
    let target = bounded_text(
        record.get("target"),
        WORKFLOW_RUNS_LIMITS.max_last_tool_target_length,
    );
    Some(WorkflowRunNodeLastTool { name, target })
}

/// Clipped to the wire bound; an empty string counts as absent.
///
/// The producer side clipped once already (the engine's `INSTRUCTIONS_HEAD_MAX_CHARS` /
/// `LAST_TOOL_TARGET_MAX_CHARS`); this is the second gate, the same family and reason as
/// `boundedActorName` / `boundedPhaseName`: an overlong string would make the renderer reject
/// every later frame of the parent session. **Truncated directly, without an ellipsis**: the
/// summary is a head anyway, a continuation mark is the renderer's business, the protocol only
/// guarantees validity.
fn bounded_text(value: Option<&Value>, limit: usize) -> Option<String> {
    let Some(Value::String(text)) = value else {
        return None;
    };
    let text = utf16::slice(text, 0, limit as i64);
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn node(value: Value) -> WorkflowRunNode {
        serde_json::from_value(value).expect("node")
    }

    #[test]
    fn birth_events_clear_counters_and_progress_updates_known_nodes() {
        let previous = node(json!({"siteId": "s", "ordinal": 0, "phase": "executing",
            "instructionsHead": "do it", "turn": 3, "toolCalls": 5,
            "lastTool": {"name": "Read"}}));
        let carried = carry_node_progress("node-executing", &Map::new(), Some(&previous));
        assert_eq!(carried.turn, Some(3));
        assert_eq!(carried.instructions_head.as_deref(), Some("do it"));
        let requeued = carry_node_progress("node-queued", &Map::new(), Some(&previous));
        assert_eq!(requeued, NodeProgressFields::default());
        let cached = json!({"cached": true});
        let cached_settled = carry_node_progress(
            "node-settled",
            cached.as_object().expect("object"),
            Some(&previous),
        );
        assert_eq!(cached_settled.turn, None);
        assert_eq!(cached_settled.instructions_head.as_deref(), Some("do it"));

        let mut run: WorkflowRunState = serde_json::from_value(json!({
            "runId": "r", "status": "running", "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": [], "nodes": [previous], "lastEventSequence": 1
        }))
        .expect("run");
        let progress = json!({"turn": 0, "toolCalls": 0,
            "lastTool": {"name": "", "target": "x"}});
        run = reduce_node_progress(
            run,
            &WorkflowInstanceRef {
                site_id: "s".to_string(),
                ordinal: 0,
            },
            progress.as_object().expect("object"),
        );
        assert_eq!(run.nodes[0].turn, Some(3));
        assert_eq!(run.nodes[0].tool_calls, Some(0));
        assert_eq!(
            run.nodes[0]
                .last_tool
                .as_ref()
                .map(|tool| tool.name.as_str()),
            Some("Read")
        );
    }
}
