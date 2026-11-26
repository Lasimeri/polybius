//! Port of `packages/shared/src/zcode-protocol-v4/wire-reassembly.ts`: V4 physical wire
//! reassembly. Every fragment only enters staging; only after bytes, checksum, UTF-8, JSON and
//! schema all pass is one logical frame produced that can be applied atomically.
//!
//! Differences from the TypeScript: the frame schema is a `zc_schema::Schema` and the parsed
//! frame is deserialized into `F`; a value the schema accepts but `F` cannot hold is rejected
//! like a schema failure. `maxAssemblyBytes` is an `f64` as in the TypeScript (non-finite or
//! non-positive values are rejected, fractions floored).

use std::collections::HashMap;

use serde::de::DeserializeOwned;
use serde_json::Value;
use zc_schema::Schema;

use super::core::PROTOCOL_V4_LIMITS;
use super::wire::{TopicFrameDeliveryKind, TopicWireFrame};
use super::wire_binary::{crc32_wire_bytes, decode_wire_base64};
use super::wire_fault::WIRE_FAULT_INVALID_PAYLOAD;

/// The result of [`reassemble_topic_wire_frames`].
#[derive(Debug, Clone, PartialEq)]
pub enum ReassembleTopicWireFramesResult<F> {
    /// `kind: "complete"`.
    Complete {
        /// The parsed logical frame.
        frame: F,
        /// What the frame is for.
        delivery_kind: TopicFrameDeliveryKind,
    },
    /// `kind: "incomplete"`.
    Incomplete {
        /// The logical frame.
        logical_frame_id: String,
        /// The fragment indexes still missing.
        missing_indexes: Vec<u64>,
    },
    /// `kind: "rejected"`.
    Rejected {
        /// The reason code.
        reason_code: String,
    },
}

fn rejected<F>(reason_code: &str) -> ReassembleTopicWireFramesResult<F> {
    ReassembleTopicWireFramesResult::Rejected {
        reason_code: reason_code.to_string(),
    }
}

fn encode_json_len(value: &Value) -> usize {
    zc_json::stringify::to_string(value).len()
}

fn frame_matches_envelope(frame: &Value, topic: &str, subscription_id: &str) -> bool {
    let Value::Object(record) = frame else {
        return false;
    };
    record.get("topic").and_then(Value::as_str) == Some(topic)
        && record.get("subscriptionId").and_then(Value::as_str) == Some(subscription_id)
}

fn parse_frame<F: DeserializeOwned>(
    frame_schema: &Schema,
    value: &Value,
    delivery_kind: TopicFrameDeliveryKind,
) -> ReassembleTopicWireFramesResult<F> {
    let parsed = frame_schema.safe_parse(value);
    let frame = parsed
        .data
        .filter(|_| parsed.success)
        .and_then(|data| zc_schema::typed::from_value::<F>(data).ok());
    match frame {
        Some(frame) => ReassembleTopicWireFramesResult::Complete {
            frame,
            delivery_kind,
        },
        None => rejected(WIRE_FAULT_INVALID_PAYLOAD),
    }
}

/// The options of [`reassemble_topic_wire_frames`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ReassembleTopicWireFramesOptions {
    /// The assembly limit (default and maximum `logicalFrameAssemblyMaxBytes`).
    pub max_assembly_bytes: Option<f64>,
}

/// `reassembleTopicWireFrames`.
pub fn reassemble_topic_wire_frames<F: DeserializeOwned>(
    wires: &[TopicWireFrame<Value>],
    frame_schema: &Schema,
    options: Option<ReassembleTopicWireFramesOptions>,
) -> ReassembleTopicWireFramesResult<F> {
    let Some(first) = wires.first() else {
        return rejected("proto.frameAssemblyEmpty");
    };
    let requested_max_assembly_bytes = options
        .unwrap_or_default()
        .max_assembly_bytes
        .unwrap_or(PROTOCOL_V4_LIMITS.logical_frame_assembly_max_bytes as f64);
    if !requested_max_assembly_bytes.is_finite() || requested_max_assembly_bytes <= 0.0 {
        return rejected("proto.invalidLimit.maxAssemblyBytes");
    }
    let max_assembly_bytes = (requested_max_assembly_bytes.floor() as u64)
        .min(PROTOCOL_V4_LIMITS.logical_frame_assembly_max_bytes);

    let (
        first_id,
        first_ordinal,
        first_delivery,
        first_topic,
        first_subscription,
        first_count,
        first_bytes,
        first_checksum,
    ) = match first {
        TopicWireFrame::Complete {
            delivery_kind,
            topic,
            subscription_id,
            frame,
            ..
        } => {
            if wires.len() != 1 || !frame_matches_envelope(frame, topic, subscription_id) {
                return rejected("proto.frameAssemblyMetadataMismatch");
            }
            if encode_json_len(frame) as u64 > max_assembly_bytes {
                // complete and fragment are two physical carriers of the same logical frame;
                // limiting only fragments would let a receiver bypass the 16 MiB bound of the
                // authoritative state.
                return rejected("proto.frameAssemblyTooLarge");
            }
            return parse_frame(frame_schema, frame, *delivery_kind);
        }
        TopicWireFrame::Fragment {
            logical_frame_id,
            logical_frame_ordinal,
            delivery_kind,
            topic,
            subscription_id,
            fragment_count,
            logical_bytes,
            checksum,
            ..
        } => (
            logical_frame_id,
            *logical_frame_ordinal,
            *delivery_kind,
            topic,
            subscription_id,
            *fragment_count,
            *logical_bytes,
            checksum,
        ),
    };

    if first_count > PROTOCOL_V4_LIMITS.logical_frame_assembly_max_fragments {
        // Fix: fragmentCount used to be bounded only by logicalBytes, and malicious metadata
        // could produce tens of millions of missingIndexes on the missing-fragment path; the
        // protocol's hard bound stops the unbounded allocation first.
        return rejected("proto.frameFragmentCountExceeded");
    }
    if first_bytes > max_assembly_bytes {
        return rejected("proto.frameAssemblyTooLarge");
    }

    let mut fragments: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut decoded_byte_total: u64 = 0;
    for wire in wires {
        let TopicWireFrame::Fragment {
            logical_frame_id,
            logical_frame_ordinal,
            delivery_kind,
            topic,
            subscription_id,
            fragment_index,
            fragment_count,
            logical_bytes,
            checksum,
            data_base64,
            ..
        } = wire
        else {
            return rejected("proto.frameAssemblyMetadataMismatch");
        };
        if logical_frame_id != first_id
            || *logical_frame_ordinal != first_ordinal
            || *delivery_kind != first_delivery
            || topic != first_topic
            || subscription_id != first_subscription
            || *fragment_count != first_count
            || *logical_bytes != first_bytes
            || checksum.algorithm != first_checksum.algorithm
            || checksum.value != first_checksum.value
            || fragment_count > logical_bytes
            || fragment_index >= fragment_count
        {
            return rejected("proto.frameAssemblyMetadataMismatch");
        }
        let Some(decoded) = decode_wire_base64(data_base64) else {
            return rejected("proto.frameAssemblyInvalidBase64");
        };
        if let Some(previous) = fragments.get(fragment_index) {
            if *previous != decoded {
                return rejected("proto.frameAssemblyFragmentConflict");
            }
            continue;
        }
        let next_decoded_byte_total = decoded_byte_total + decoded.len() as u64;
        if next_decoded_byte_total > max_assembly_bytes {
            // The total must not be counted only once every fragment arrived; it is checked on
            // every accepted fragment, so the cumulative memory of the staging assembly stays
            // within the protocol bound throughout.
            return rejected("proto.frameAssemblyTooLarge");
        }
        if next_decoded_byte_total > first_bytes {
            return rejected("proto.frameAssemblyLengthMismatch");
        }
        fragments.insert(*fragment_index, decoded);
        decoded_byte_total = next_decoded_byte_total;
    }

    let missing_indexes: Vec<u64> = (0..first_count)
        .filter(|index| !fragments.contains_key(index))
        .collect();
    if !missing_indexes.is_empty() {
        return ReassembleTopicWireFramesResult::Incomplete {
            logical_frame_id: first_id.clone(),
            missing_indexes,
        };
    }
    if decoded_byte_total != first_bytes {
        return rejected("proto.frameAssemblyLengthMismatch");
    }

    let mut logical = Vec::with_capacity(decoded_byte_total as usize);
    for index in 0..first_count {
        if let Some(fragment) = fragments.get(&index) {
            logical.extend_from_slice(fragment);
        }
    }
    if crc32_wire_bytes(&logical) != first_checksum.value {
        return rejected("proto.frameAssemblyChecksumMismatch");
    }

    // `new TextDecoder("utf-8", { fatal: true })` rejects invalid UTF-8 and drops a leading
    // byte order mark.
    let Ok(decoded) = String::from_utf8(logical) else {
        return rejected("proto.frameAssemblyInvalidUtf8");
    };
    let text = decoded.strip_prefix('\u{feff}').unwrap_or(&decoded);
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return rejected("proto.frameAssemblyInvalidJson");
    };
    if !frame_matches_envelope(&value, first_topic, first_subscription) {
        return rejected("proto.frameAssemblyMetadataMismatch");
    }
    parse_frame(frame_schema, &value, first_delivery)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_schema::{object, string};

    use super::*;
    use crate::zcode_protocol_v4::core::V4_WIRE_PROTOCOL_VERSION;
    use crate::zcode_protocol_v4::wire::{TopicWireChecksum, TopicWireChecksumAlgorithm};
    use crate::zcode_protocol_v4::wire_binary::encode_wire_bytes_base64;

    fn schema() -> Schema {
        object([
            ("topic", string()),
            ("subscriptionId", string()),
            ("body", string()),
        ])
    }

    fn fragments(frame: &Value, chunk: usize) -> Vec<TopicWireFrame<Value>> {
        let bytes = zc_json::stringify::to_string(frame).into_bytes();
        let count = bytes.len().div_ceil(chunk);
        let checksum = TopicWireChecksum {
            algorithm: TopicWireChecksumAlgorithm::Crc32,
            value: crc32_wire_bytes(&bytes),
        };
        (0..count)
            .map(|index| TopicWireFrame::Fragment {
                wire_version: V4_WIRE_PROTOCOL_VERSION,
                delivery_kind: TopicFrameDeliveryKind::Online,
                logical_frame_id: "f".to_string(),
                logical_frame_ordinal: 1,
                topic: "t".to_string(),
                subscription_id: "s".to_string(),
                fragment_index: index as u64,
                fragment_count: count as u64,
                logical_bytes: bytes.len() as u64,
                checksum: checksum.clone(),
                data_base64: encode_wire_bytes_base64(
                    &bytes[index * chunk..bytes.len().min((index + 1) * chunk)],
                ),
            })
            .collect()
    }

    #[test]
    fn reassembles_fragments_and_reports_missing_ones() {
        let frame = json!({"topic": "t", "subscriptionId": "s", "body": "x".repeat(50)});
        let wires = fragments(&frame, 16);
        let result: ReassembleTopicWireFramesResult<Value> =
            reassemble_topic_wire_frames(&wires, &schema(), None);
        assert_eq!(
            result,
            ReassembleTopicWireFramesResult::Complete {
                frame: frame.clone(),
                delivery_kind: TopicFrameDeliveryKind::Online,
            }
        );
        let partial: ReassembleTopicWireFramesResult<Value> =
            reassemble_topic_wire_frames(&wires[1..], &schema(), None);
        assert!(matches!(
            partial,
            ReassembleTopicWireFramesResult::Incomplete { ref missing_indexes, .. }
                if missing_indexes == &[0]
        ));
        let empty: ReassembleTopicWireFramesResult<Value> =
            reassemble_topic_wire_frames(&[], &schema(), None);
        assert_eq!(empty, rejected("proto.frameAssemblyEmpty"));
        let too_small: ReassembleTopicWireFramesResult<Value> = reassemble_topic_wire_frames(
            &wires,
            &schema(),
            Some(ReassembleTopicWireFramesOptions {
                max_assembly_bytes: Some(10.0),
            }),
        );
        assert_eq!(too_small, rejected("proto.frameAssemblyTooLarge"));
        let wrong_topic = json!({"topic": "other", "subscriptionId": "s", "body": "b"});
        let mismatch: ReassembleTopicWireFramesResult<Value> =
            reassemble_topic_wire_frames(&fragments(&wrong_topic, 8), &schema(), None);
        assert_eq!(mismatch, rejected("proto.frameAssemblyMetadataMismatch"));
    }
}
