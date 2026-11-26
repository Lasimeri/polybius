//! Port of `packages/shared/src/zcode-protocol-v4/fork.ts`: the fixed logical-turn boundary of a
//! V4 stable assistant fork.
//!
//! Differences from the TypeScript:
//! - `StableForkTargetResolution` (an in-process result, never on the wire) is an enum:
//!   `{ ok: true, target }` is [`StableForkTargetResolution::Resolved`] and
//!   `{ ok: false, reasonCode }` is [`StableForkTargetResolution::Rejected`], whose reason codes
//!   are the enum [`StableForkRejectionReason`].

use serde::{Deserialize, Serialize};
use zc_schema::{PathSegment, RefineParams, Schema, array, object, string};

/// The fixed logical-turn boundary of a V4 stable assistant fork.
pub fn stable_fork_target_schema() -> Schema {
    object([
        ("productTurnId", string().min(1)),
        ("transcriptTurnId", string().min(1)),
        ("orderedMessageIds", array(string().min(1)).min(1)),
        ("boundaryMessageId", string().min(1)),
    ])
    .strict()
    .refine(
        |target| {
            let last = target
                .get("orderedMessageIds")
                .and_then(serde_json::Value::as_array)
                .and_then(|ids| ids.last());
            last == target.get("boundaryMessageId")
        },
        RefineParams::new()
            .message("boundaryMessageId must be the final orderedMessageId")
            .path(vec![PathSegment::Key("boundaryMessageId".to_owned())]),
    )
}

/// The type inferred from [`stable_fork_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StableForkTarget {
    /// The product turn the fork stands on.
    pub product_turn_id: String,
    /// The transcript (runtime) turn the fork stands on.
    pub transcript_turn_id: String,
    /// The messages of the logical turn in order (at least one).
    pub ordered_message_ids: Vec<String>,
    /// The final message of `ordered_message_ids`.
    pub boundary_message_id: String,
}

/// Why a fork target cannot be resolved (`reasonCode` of a rejected resolution).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StableForkRejectionReason {
    /// `"guard.forkAssistantOnly"`
    #[serde(rename = "guard.forkAssistantOnly")]
    ForkAssistantOnly,
    /// `"guard.forkTargetNotStable"`
    #[serde(rename = "guard.forkTargetNotStable")]
    ForkTargetNotStable,
    /// `"guard.forkTargetAmbiguous"`
    #[serde(rename = "guard.forkTargetAmbiguous")]
    ForkTargetAmbiguous,
    /// `"guard.compactOperationLock"`
    #[serde(rename = "guard.compactOperationLock")]
    CompactOperationLock,
}

impl StableForkRejectionReason {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            StableForkRejectionReason::ForkAssistantOnly => "guard.forkAssistantOnly",
            StableForkRejectionReason::ForkTargetNotStable => "guard.forkTargetNotStable",
            StableForkRejectionReason::ForkTargetAmbiguous => "guard.forkTargetAmbiguous",
            StableForkRejectionReason::CompactOperationLock => "guard.compactOperationLock",
        }
    }
}

/// The result of resolving the stable fork target of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StableForkTargetResolution {
    /// `{ ok: true; target }`
    Resolved {
        /// The resolved target.
        target: StableForkTarget,
    },
    /// `{ ok: false; reasonCode }`
    Rejected {
        /// Why the target cannot be resolved.
        reason_code: StableForkRejectionReason,
    },
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn target(ids: Value, boundary: &str) -> Value {
        json!({
            "productTurnId": "product-1",
            "transcriptTurnId": "runtime-1",
            "orderedMessageIds": ids,
            "boundaryMessageId": boundary
        })
    }

    #[test]
    fn fixes_product_and_transcript_turn_and_the_ordered_boundary() {
        let sample = target(
            json!(["user-1", "assistant-tool", "tool-1", "assistant-final"]),
            "assistant-final",
        );
        let parsed = stable_fork_target_schema()
            .parse(&sample)
            .expect("valid target");
        assert_eq!(parsed, sample);
        let typed: StableForkTarget = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.ordered_message_ids.len(), 4);
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&sample)
        );
    }

    #[test]
    fn rejects_an_empty_list_and_a_boundary_that_is_not_the_last_message() {
        let schema = stable_fork_target_schema();
        assert!(
            !schema
                .safe_parse(&target(json!([]), "assistant-final"))
                .success
        );
        let error = schema
            .parse(&target(
                json!(["user-1", "assistant-other"]),
                "assistant-final",
            ))
            .expect_err("boundary is not final");
        assert!(error.message().contains("boundaryMessageId"));
        assert_eq!(
            error.issues[0].message,
            "boundaryMessageId must be the final orderedMessageId"
        );
        assert_eq!(
            error.issues[0].path,
            vec![PathSegment::Key("boundaryMessageId".to_owned())]
        );
    }

    #[test]
    fn rejection_reasons_round_trip() {
        let cases = [
            StableForkRejectionReason::ForkAssistantOnly,
            StableForkRejectionReason::ForkTargetNotStable,
            StableForkRejectionReason::ForkTargetAmbiguous,
            StableForkRejectionReason::CompactOperationLock,
        ];
        for reason in cases {
            let value = serde_json::to_value(reason).expect("serializes");
            assert_eq!(value, json!(reason.as_str()));
            let back: StableForkRejectionReason = serde_json::from_value(value).expect("reads");
            assert_eq!(back, reason);
        }
    }
}
