//! Port of `apps/zcode-cli/packages/core/src/agent/tool-part-order.ts` (14 lines): which tool
//! parts of a stored assistant message the provider history uses, and in which order.
//!
//! The original compares part objects by identity (`latestByCallId.get(id) === part`); here a
//! part is the latest of its call when no later part has the same call id. The selected parts
//! are returned by reference, as the original returns the same objects.

use zc_contracts::interfaces::session_store_port::ToolPart;

/// `selectToolPartsForHistory(parts)`: the last part of every call, sorted by declaration
/// index when every selected part has one, in stored order otherwise.
pub fn select_tool_parts_for_history(parts: &[ToolPart]) -> Vec<&ToolPart> {
    // An early failed execution or a stream recovery creates a new part; for one declaration
    // only the last created record is restored, and a late update of an old part does not
    // change the choice. The chosen records keep their physical order; the original parts
    // still serve the UI and the restoration of the file-read state.
    let mut latest_parts: Vec<&ToolPart> = parts
        .iter()
        .enumerate()
        .filter(|(index, part)| {
            !parts[index + 1..]
                .iter()
                .any(|later| later.call_id == part.call_id)
        })
        .map(|(_, part)| part)
        .collect();
    if latest_parts
        .iter()
        .any(|part| part.declaration_index.is_none())
    {
        // Old records or mixed versions may lack the declaration index; the whole group keeps
        // its original order.
        return latest_parts;
    }
    // Read-only tools may be persisted first; provider calls and results share the
    // declaration order, without changing the UI's original parts.
    latest_parts.sort_by_key(|part| part.declaration_index);
    latest_parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn part(id: &str, call_id: &str, declaration_index: Option<i64>) -> ToolPart {
        let mut value = json!({
            "id": id, "sessionID": "sess_a", "messageID": "msg_a", "type": "tool",
            "callID": call_id, "tool": "Read",
            "state": {"status": "pending", "input": {}, "raw": ""}
        });
        if let Some(index) = declaration_index {
            value["declarationIndex"] = json!(index);
        }
        serde_json::from_value(value).unwrap()
    }

    fn ids(parts: &[&ToolPart]) -> Vec<String> {
        parts.iter().map(|part| part.id.clone()).collect()
    }

    // Pinned by lanes/t5/substrate_probe.ts ("parts.sorted", "parts.legacy", "parts.empty").
    #[test]
    fn the_latest_part_of_each_call_in_declaration_order() {
        let sorted = [
            part("p1", "c1", Some(2)),
            part("p2", "c2", Some(0)),
            part("p3", "c1", Some(1)),
            part("p4", "c3", Some(1)),
        ];
        assert_eq!(
            ids(&select_tool_parts_for_history(&sorted)),
            ["p2", "p3", "p4"]
        );
        let legacy = [
            part("p1", "c1", Some(2)),
            part("p2", "c2", None),
            part("p3", "c3", Some(0)),
        ];
        assert_eq!(
            ids(&select_tool_parts_for_history(&legacy)),
            ["p1", "p2", "p3"]
        );
        assert!(select_tool_parts_for_history(&[]).is_empty());
    }
}
