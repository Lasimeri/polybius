//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/workspace-checkpoint-persistence.ts`
//! (266 lines): the session entry that keeps a workspace checkpoint (`runtime/workspace_checkpoint`,
//! id `workspace-checkpoint:<event id>`, data `{ eventId, payload, sequenceNumber, traceId,
//! turnId? }`), and reading it back. Pinned by lanes/t2/checkpoint_probe.ts run 1796137418613.
//!
//! The screen has no session event log: the store builds the entry from the checkpoint it takes
//! (polybius `chat_store.rs`), and the `sequenceNumber` is the session's next checkpoint number
//! there (the original's is the event's place in the log). Not ported:
//! `persistWorkspaceFileRewindEntry` and `restoreWorkspaceFileRewindEntries` (the
//! `file_summary_rewind` of the protocol server's file panel, not reachable from the TUI), and
//! `restoreWorkspaceCheckpointEntries` (it replays entries into the event log; the store reads
//! the entries directly).

use serde_json::{Map, Value, json};
use zc_contracts::rewind::index::{CheckpointCreatedPayload, parse_checkpoint_created_payload};

/// `SESSION_ENTRY_WORKSPACE_CHECKPOINT`.
pub const SESSION_ENTRY_WORKSPACE_CHECKPOINT: &str = "runtime/workspace_checkpoint";

/// The entry id of a checkpoint event (`persistWorkspaceCheckpointEntry`).
pub fn workspace_checkpoint_entry_id(event_id: &str) -> String {
    format!("workspace-checkpoint:{event_id}")
}

/// `PersistedWorkspaceEvent` of a checkpoint, in the original's key order.
pub fn workspace_checkpoint_entry_data(
    event_id: &str,
    payload: &CheckpointCreatedPayload,
    sequence_number: i64,
    trace_id: &str,
    turn_id: Option<&str>,
) -> Value {
    let mut data = Map::new();
    data.insert("eventId".to_string(), json!(event_id));
    data.insert(
        "payload".to_string(),
        serde_json::to_value(payload).unwrap_or(Value::Null),
    );
    data.insert("sequenceNumber".to_string(), json!(sequence_number));
    data.insert("traceId".to_string(), json!(trace_id));
    if let Some(turn_id) = turn_id {
        data.insert("turnId".to_string(), json!(turn_id));
    }
    Value::Object(data)
}

/// A saved checkpoint entry read back (`readPersistedWorkspaceCheckpoint`): its payload and
/// sequence number; `None` for an entry of another shape.
pub fn read_persisted_workspace_checkpoint(
    data: &Value,
) -> Option<(CheckpointCreatedPayload, i64)> {
    let data = data.as_object()?;
    data.get("eventId")?.as_str()?;
    let sequence = data.get("sequenceNumber")?.as_f64()? as i64;
    let payload = parse_checkpoint_created_payload(data.get("payload")?).ok()?;
    Some((payload, sequence))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The entry of lanes/t2/checkpoint_probe.ts (ids replaced by placeholders).
    #[test]
    fn the_entry_is_written_and_read_as_the_original() {
        let payload: CheckpointCreatedPayload = serde_json::from_value(json!({
            "checkpointId": "checkpoint_c1", "messageId": "msg_p", "targetMessageId": "msg_p",
            "toolMessageId": "msg_t", "scope": "workspace", "snapshotRef": "zcode-artifact://sess_a/tool-result-x",
            "diffRef": "zcode-artifact://sess_a/tool-result-x", "fileCount": 1,
        }))
        .expect("a payload");
        let data = workspace_checkpoint_entry_data("e1", &payload, 37, "t1", Some("turn_1"));
        assert_eq!(
            zc_json::stringify::to_string(&data),
            r#"{"eventId":"e1","payload":{"checkpointId":"checkpoint_c1","messageId":"msg_p","targetMessageId":"msg_p","toolMessageId":"msg_t","scope":"workspace","snapshotRef":"zcode-artifact://sess_a/tool-result-x","diffRef":"zcode-artifact://sess_a/tool-result-x","fileCount":1},"sequenceNumber":37,"traceId":"t1","turnId":"turn_1"}"#
        );
        assert_eq!(
            read_persisted_workspace_checkpoint(&data),
            Some((payload, 37))
        );
        assert_eq!(
            read_persisted_workspace_checkpoint(&json!({ "mode": "build" })),
            None
        );
        assert_eq!(
            workspace_checkpoint_entry_id("e1"),
            "workspace-checkpoint:e1"
        );
    }
}
