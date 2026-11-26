//! Port of `packages/shared/src/zcode-protocol-v4/wire.ts`: the V4 physical wire schema. A
//! logical topic frame keeps its atomic seq semantics; oversized frames are split only at the
//! UTF-8 byte level. The codec and reassembly pure functions are in wire-codec.
//!
//! The candidate union holds the two passthrough candidate structs (unknown keys kept in
//! `extra`) as newtype variants; [`TopicWireFrame`] is generic over the frame type like the
//! TypeScript.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::MAX_SAFE_INTEGER;
use zc_regex::JsRegex;
use zc_schema::{
    IssueSpec, PathSegment, Schema, discriminated_union, enum_, literal, number, object, string,
    unknown,
};

use super::core::{PROTOCOL_V4_LIMITS, V4_WIRE_PROTOCOL_VERSION};
use super::wire_binary::topic_wire_base64_schema;

/// The checksum of a fragment.
pub fn topic_wire_checksum_schema() -> Schema {
    object([
        ("algorithm", literal("crc32")),
        (
            "value",
            string()
                .regex(JsRegex::new("^[0-9a-f]{8}$", "u").expect("the checksum pattern is valid")),
        ),
    ])
    .strict()
}

/// The literal `algorithm: "crc32"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TopicWireChecksumAlgorithm {
    /// `"crc32"`
    #[default]
    #[serde(rename = "crc32")]
    Crc32,
}

/// The type inferred from [`topic_wire_checksum_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicWireChecksum {
    /// Always `"crc32"`.
    pub algorithm: TopicWireChecksumAlgorithm,
    /// Eight lower-case hex digits.
    pub value: String,
}

/// The authoritative mark of what a physical frame is for, set by the publisher reservation;
/// consumers must never guess it from RPC timing.
pub fn topic_frame_delivery_kind_schema() -> Schema {
    enum_(&["initial", "online", "recovery"])
}

/// The type inferred from [`topic_frame_delivery_kind_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TopicFrameDeliveryKind {
    /// `"initial"`
    Initial,
    /// `"online"`
    Online,
    /// `"recovery"`
    Recovery,
}

/// A physical wire frame: a complete logical frame or one fragment of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum TopicWireFrame<F> {
    /// `kind: "complete"`
    #[serde(rename = "complete")]
    Complete {
        /// Always [`V4_WIRE_PROTOCOL_VERSION`].
        wire_version: i64,
        /// What the frame is for.
        delivery_kind: TopicFrameDeliveryKind,
        /// The logical frame.
        logical_frame_id: String,
        /// The ordinal of the logical frame.
        logical_frame_ordinal: u64,
        /// The topic.
        topic: String,
        /// The subscription.
        subscription_id: String,
        /// The logical frame.
        frame: F,
    },
    /// `kind: "fragment"`
    #[serde(rename = "fragment")]
    Fragment {
        /// Always [`V4_WIRE_PROTOCOL_VERSION`].
        wire_version: i64,
        /// What the frame is for.
        delivery_kind: TopicFrameDeliveryKind,
        /// The logical frame.
        logical_frame_id: String,
        /// The ordinal of the logical frame.
        logical_frame_ordinal: u64,
        /// The topic.
        topic: String,
        /// The subscription.
        subscription_id: String,
        /// The fragment index.
        fragment_index: u64,
        /// The number of fragments.
        fragment_count: u64,
        /// The size of the logical frame in bytes.
        logical_bytes: u64,
        /// The checksum of the logical frame.
        checksum: TopicWireChecksum,
        /// The fragment bytes in base64.
        data_base64: String,
    },
}

/// The service boundary validates only the outer shape that can be routed and metered safely;
/// the full validation of range, base64, checksum and logical payload must produce typed faults
/// in the assembler after ownership filtering.
pub fn topic_wire_frame_candidate_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            object([
                ("wireVersion", literal(V4_WIRE_PROTOCOL_VERSION)),
                ("kind", literal("complete")),
                // Ownership routing reads only topic and subId; a bad deliveryKind must reach the
                // owned assembler and produce a typed fault instead of a warn/drop at the
                // service boundary that leaves the store waiting forever.
                ("deliveryKind", unknown().optional()),
                ("logicalFrameId", string().min(1)),
                ("logicalFrameOrdinal", number()),
                ("topic", string().min(1)),
                ("subscriptionId", string().min(1)),
                // The inner payload is deliberately not validated at the service route
                // boundary; missing, mistyped or extra keys become typed faults in the assembler
                // after ownership, so an early warn/drop never leaves a permanent loading state.
                ("frame", unknown().optional()),
            ])
            .passthrough(),
            object([
                ("wireVersion", literal(V4_WIRE_PROTOCOL_VERSION)),
                ("kind", literal("fragment")),
                ("deliveryKind", unknown().optional()),
                ("logicalFrameId", string().min(1)),
                ("logicalFrameOrdinal", number()),
                ("topic", string().min(1)),
                ("subscriptionId", string().min(1)),
                ("fragmentIndex", unknown().optional()),
                ("fragmentCount", unknown().optional()),
                ("logicalBytes", unknown().optional()),
                ("checksum", unknown().optional()),
                ("dataBase64", unknown().optional()),
            ])
            .passthrough(),
        ],
    )
}

/// A complete frame candidate (`kind: "complete"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicWireCompleteCandidate {
    /// Always [`V4_WIRE_PROTOCOL_VERSION`].
    pub wire_version: i64,
    /// Unvalidated delivery kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_kind: Option<Value>,
    /// The logical frame.
    pub logical_frame_id: String,
    /// The ordinal (unvalidated number).
    pub logical_frame_ordinal: f64,
    /// The topic.
    pub topic: String,
    /// The subscription.
    pub subscription_id: String,
    /// The unvalidated frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Value>,
    /// Unknown keys, kept.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A fragment candidate (`kind: "fragment"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicWireFragmentCandidate {
    /// Always [`V4_WIRE_PROTOCOL_VERSION`].
    pub wire_version: i64,
    /// Unvalidated delivery kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_kind: Option<Value>,
    /// The logical frame.
    pub logical_frame_id: String,
    /// The ordinal (unvalidated number).
    pub logical_frame_ordinal: f64,
    /// The topic.
    pub topic: String,
    /// The subscription.
    pub subscription_id: String,
    /// Unvalidated fragment index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fragment_index: Option<Value>,
    /// Unvalidated fragment count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fragment_count: Option<Value>,
    /// Unvalidated logical size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_bytes: Option<Value>,
    /// Unvalidated checksum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<Value>,
    /// Unvalidated base64 data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_base64: Option<Value>,
    /// Unknown keys, kept.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The type inferred from [`topic_wire_frame_candidate_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TopicWireFrameCandidate {
    /// `kind: "complete"`
    #[serde(rename = "complete")]
    Complete(Box<TopicWireCompleteCandidate>),
    /// `kind: "fragment"`
    #[serde(rename = "fragment")]
    Fragment(Box<TopicWireFragmentCandidate>),
}

fn custom_issue(message: &str, key: &str) -> IssueSpec {
    IssueSpec::custom(message).path(vec![PathSegment::Key(key.to_owned())])
}

/// The full schema of a physical wire frame whose logical frame follows `frame_schema`.
pub fn create_topic_wire_frame_schema(frame_schema: Schema) -> Schema {
    let ordinal = || number().int().positive().max(MAX_SAFE_INTEGER);
    discriminated_union(
        "kind",
        vec![
            object([
                ("wireVersion", literal(V4_WIRE_PROTOCOL_VERSION)),
                ("kind", literal("complete")),
                ("deliveryKind", topic_frame_delivery_kind_schema()),
                ("logicalFrameId", string().min(1)),
                ("logicalFrameOrdinal", ordinal()),
                ("topic", string().min(1)),
                ("subscriptionId", string().min(1)),
                ("frame", frame_schema),
            ])
            .strict(),
            object([
                ("wireVersion", literal(V4_WIRE_PROTOCOL_VERSION)),
                ("kind", literal("fragment")),
                ("deliveryKind", topic_frame_delivery_kind_schema()),
                ("logicalFrameId", string().min(1)),
                ("logicalFrameOrdinal", ordinal()),
                ("topic", string().min(1)),
                ("subscriptionId", string().min(1)),
                ("fragmentIndex", number().int().nonnegative()),
                (
                    "fragmentCount",
                    number()
                        .int()
                        .positive()
                        .max(PROTOCOL_V4_LIMITS.logical_frame_assembly_max_fragments),
                ),
                ("logicalBytes", number().int().positive()),
                ("checksum", topic_wire_checksum_schema()),
                ("dataBase64", topic_wire_base64_schema()),
            ])
            .strict(),
        ],
    )
    .super_refine(|wire, context| {
        if wire["kind"] == "fragment" {
            let index = wire["fragmentIndex"].as_f64().unwrap_or(f64::NAN);
            let count = wire["fragmentCount"].as_f64().unwrap_or(f64::NAN);
            let bytes = wire["logicalBytes"].as_f64().unwrap_or(f64::NAN);
            if index >= count {
                context.add_issue(custom_issue(
                    "fragmentIndex must be smaller than fragmentCount",
                    "fragmentIndex",
                ));
            }
            if count > bytes {
                context.add_issue(custom_issue(
                    "fragmentCount cannot exceed logicalBytes",
                    "fragmentCount",
                ));
            }
            return;
        }
        let frame = &wire["frame"];
        if frame.get("topic") != wire.get("topic") {
            context.add_issue(custom_issue(
                "complete wire topic must match logical frame topic",
                "topic",
            ));
        }
        if frame.get("subscriptionId") != wire.get("subscriptionId") {
            context.add_issue(custom_issue(
                "complete wire subscriptionId must match logical frame subscriptionId",
                "subscriptionId",
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn fragment(index: u64, count: u64, bytes: u64) -> Value {
        json!({
            "wireVersion": 3, "kind": "fragment", "deliveryKind": "online",
            "logicalFrameId": "f", "logicalFrameOrdinal": 1, "topic": "t",
            "subscriptionId": "s", "fragmentIndex": index, "fragmentCount": count,
            "logicalBytes": bytes, "checksum": {"algorithm": "crc32", "value": "55bc801d"},
            "dataBase64": "AQID"
        })
    }

    #[test]
    fn fragments_check_index_count_and_bytes() {
        let schema = create_topic_wire_frame_schema(unknown());
        let parsed = schema.parse(&fragment(0, 2, 3)).expect("valid fragment");
        let typed: TopicWireFrame<Value> =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let error = schema
            .parse(&fragment(2, 2, 3))
            .expect_err("index too large");
        assert_eq!(
            error.issues[0].message,
            "fragmentIndex must be smaller than fragmentCount"
        );
        let error = schema
            .parse(&fragment(0, 4, 3))
            .expect_err("count too large");
        assert_eq!(
            error.issues[0].message,
            "fragmentCount cannot exceed logicalBytes"
        );
        assert!(!schema.safe_parse(&fragment(0, 1025, 2000)).success);
    }

    #[test]
    fn complete_frames_must_match_topic_and_subscription() {
        let schema = create_topic_wire_frame_schema(unknown());
        let complete = |topic: &str| {
            json!({
                "wireVersion": 3, "kind": "complete", "deliveryKind": "initial",
                "logicalFrameId": "f", "logicalFrameOrdinal": 1, "topic": "t",
                "subscriptionId": "s", "frame": {"topic": topic, "subscriptionId": "s"}
            })
        };
        assert!(schema.safe_parse(&complete("t")).success);
        let error = schema
            .parse(&complete("other"))
            .expect_err("topic mismatch");
        assert_eq!(
            error.issues[0].message,
            "complete wire topic must match logical frame topic"
        );
    }

    #[test]
    fn candidates_keep_unknown_keys() {
        let value = json!({
            "wireVersion": 3, "kind": "fragment", "logicalFrameId": "f",
            "logicalFrameOrdinal": 1.5, "topic": "t", "subscriptionId": "s",
            "fragmentIndex": "bad", "future": 1
        });
        let parsed = topic_wire_frame_candidate_schema()
            .parse(&value)
            .expect("candidate");
        let typed: TopicWireFrameCandidate =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        assert!(
            !topic_wire_frame_candidate_schema()
                .safe_parse(&json!({"wireVersion": 2, "kind": "complete"}))
                .success
        );
    }
}
