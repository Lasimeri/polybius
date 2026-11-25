//! Port of `packages/shared/src/zcode-protocol-v4/profiles.ts`: pure functions of the delivery
//! profile filter.
//!
//! The first step of the flush pipeline of the channel layer: filter, coalesce, frame. Recovery
//! replay goes through the same function ("pass the subscriber's profile filter first, then
//! coalesce"), which guarantees deterministic redelivery after a reconnect.
//!
//! Closing invariant (part of the golden tests): an event filtered out by a profile must in the
//! end be closed by an event that cannot be filtered. After `row.delta(inputText)` is filtered
//! out, the `row.upserted` at the finalization of the tool input must carry the complete
//! `inputText`, or a replayable subscriber ends with missing data. Any reducer change that
//! breaks this invariant hits the test "the final states of the two profiles are byte-for-byte
//! identical".
//!
//! Differences from the TypeScript: the functions take slices and return new vectors (the
//! TypeScript returns new arrays of the same elements).

use super::core::DeliveryProfile;
use super::delta::ConversationDelta;
use super::rows::ConversationRow;

/// Filters the rows by profile.
pub fn filter_conversation_rows_for_profile(
    rows: &[ConversationRow],
    _profile: &DeliveryProfile,
) -> Vec<ConversationRow> {
    // HookInvocationRow has converged to the client-safe summary shared by desktop / mobile; no
    // profile-specific full row exists for now, and the pure-function boundary is kept for
    // future controlled rows.
    rows.to_vec()
}

/// Filters a delta sequence by the `streamPaths` switches of the profile.
/// `row.delta` is filtered by streaming capability; the structurally complete rows keep the
/// same product fact in both profiles. Pure function, the input is not modified; the output
/// keeps the authoritative log order.
pub fn filter_conversation_deltas_for_profile(
    deltas: &[ConversationDelta],
    profile: &DeliveryProfile,
) -> Vec<ConversationDelta> {
    deltas
        .iter()
        .filter(|delta| match delta {
            ConversationDelta::RowDelta(row_delta) => profile.stream_paths.get(row_delta.path),
            _ => true,
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::zcode_protocol_v4::core::{DELIVERY_PROFILES, DeliveryProfileName};

    fn delta(value: serde_json::Value) -> ConversationDelta {
        zc_schema::typed::from_value(value).expect("a valid delta")
    }

    fn sample() -> Vec<ConversationDelta> {
        vec![
            delta(json!({"op": "row.delta", "rowId": 1, "path": "text", "append": "a"})),
            delta(json!({"op": "row.delta", "rowId": 2, "path": "inputText", "append": "b"})),
            delta(json!({"op": "row.delta", "rowId": 3, "path": "output.text", "append": "c"})),
            delta(json!({"op": "row.delta", "rowId": 4, "path": "summaryText", "append": "d"})),
            delta(json!({"op": "row.removed", "fromRowId": 9})),
            delta(json!({"op": "state.updated", "patch": {"revision": 3}})),
        ]
    }

    fn describe(deltas: &[ConversationDelta]) -> Vec<String> {
        deltas
            .iter()
            .map(|each| match each {
                ConversationDelta::RowDelta(row) => format!("delta:{}", row.row_id),
                ConversationDelta::RowRemoved(row) => format!("removed:{}", row.from_row_id),
                ConversationDelta::StateUpdated(_) => "state".to_string(),
                _ => "other".to_string(),
            })
            .collect()
    }

    #[test]
    fn continuous_profile_streams_every_path() {
        let profile = DELIVERY_PROFILES.get(DeliveryProfileName::Continuous);
        let kept = filter_conversation_deltas_for_profile(&sample(), profile);
        let expected = [
            "delta:1",
            "delta:2",
            "delta:3",
            "delta:4",
            "removed:9",
            "state",
        ];
        assert_eq!(describe(&kept), expected);
    }

    #[test]
    fn replayable_profile_keeps_text_and_every_structural_op() {
        let profile = DELIVERY_PROFILES.get(DeliveryProfileName::Replayable);
        let kept = filter_conversation_deltas_for_profile(&sample(), profile);
        let expected = ["delta:1", "removed:9", "state"];
        assert_eq!(describe(&kept), expected);
    }

    #[test]
    fn the_input_is_not_modified() {
        let deltas = sample();
        let before = deltas.clone();
        let profile = DELIVERY_PROFILES.get(DeliveryProfileName::Replayable);
        let _ = filter_conversation_deltas_for_profile(&deltas, profile);
        assert_eq!(deltas, before);
    }

    #[test]
    fn rows_come_back_unchanged_for_both_profiles() {
        let rows: Vec<ConversationRow> = Vec::new();
        for name in [
            DeliveryProfileName::Continuous,
            DeliveryProfileName::Replayable,
        ] {
            let profile = DELIVERY_PROFILES.get(name);
            assert_eq!(filter_conversation_rows_for_profile(&rows, profile), rows);
        }
    }
}
