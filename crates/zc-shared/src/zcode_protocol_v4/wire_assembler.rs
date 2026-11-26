//! Port of `packages/shared/src/zcode-protocol-v4/wire-assembler.ts`: the V4 incremental physical
//! assembler. After ownership filtering it accepts fragment by fragment, and only produces a
//! logical frame once checksum / UTF-8 / JSON / schema all pass.
//!
//! The ordinal, budget, validation and release of physical assembly must stay one atomic state
//! machine.
//!
//! Differences from the TypeScript:
//! - The frame schema is a `zc_schema::Schema` and the parsed frame is deserialized into `F`; a
//!   value the schema accepts but `F` cannot hold is rejected like a schema failure.
//! - The active assemblies are a `Vec` in insertion order (the iteration order of the JavaScript
//!   `Map`, observable through `expire`); an assembly is identified by its route key, ordinal and
//!   id instead of object identity.
//! - The constructor returns `Result` (`hardBound` throws a `RangeError`); limits are `u64`, so
//!   only 0 is invalid. `now` defaults to the wall clock.

use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::LazyLock;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_regex::JsRegex;
use zc_schema::Schema;

use super::core::PROTOCOL_V4_LIMITS;
use super::wire::{TopicFrameDeliveryKind, TopicWireFrameCandidate};
use super::wire_binary::{crc32_wire_bytes, decode_wire_base64};
use super::wire_codec::measure_topic_notification_envelope_bytes;
use super::wire_fault::WIRE_FAULT_INVALID_PAYLOAD;
use crate::errors::SharedError;
use crate::zcode_task_types_core::js_number;

/// A typed fault of one owned logical frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicWireAssemblyFault {
    /// A missing / bogus value must become an owned typed fault too; no purpose can be invented
    /// for it then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_kind: Option<TopicFrameDeliveryKind>,
    /// The reason code.
    pub reason_code: String,
    /// The logical frame.
    pub logical_frame_id: String,
    /// The ordinal of the logical frame.
    #[serde(with = "js_number")]
    pub logical_frame_ordinal: f64,
    /// The topic.
    pub topic: String,
    /// The subscription.
    pub subscription_id: String,
}

/// What the assembler produced.
#[derive(Debug, Clone, PartialEq)]
pub enum TopicWireAssemblyEvent<F> {
    /// `kind: "complete"`.
    Complete {
        /// The parsed logical frame.
        frame: F,
        /// What it is for.
        delivery_kind: TopicFrameDeliveryKind,
    },
    /// `kind: "fault"`.
    Fault {
        /// The fault.
        fault: TopicWireAssemblyFault,
    },
}

/// The options of [`TopicWireFrameAssembler::new`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TopicWireFrameAssemblerOptions {
    /// The largest logical frame.
    pub max_assembly_bytes: Option<u64>,
    /// The most fragments of a frame.
    pub max_fragments: Option<u64>,
    /// The most concurrent assemblies.
    pub max_concurrent_assemblies: Option<u64>,
    /// The most staged decoded bytes in total.
    pub max_staged_decoded_bytes: Option<u64>,
    /// The assembly timeout.
    pub timeout_ms: Option<u64>,
    /// The largest physical frame.
    pub max_physical_frame_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
struct FragmentAssembly {
    delivery_kind: TopicFrameDeliveryKind,
    logical_frame_id: String,
    logical_frame_ordinal: f64,
    topic: String,
    subscription_id: String,
    fragment_count: usize,
    logical_bytes: u64,
    checksum_value: String,
    fragments: Vec<Option<Vec<u8>>>,
    received_count: usize,
    decoded_bytes: u64,
    first_seen_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
struct SettledLogicalFrame {
    logical_frame_id: String,
    logical_frame_ordinal: f64,
}

/// The routing header every candidate and assembly has.
struct Header<'a> {
    delivery_kind: Option<TopicFrameDeliveryKind>,
    logical_frame_id: &'a str,
    logical_frame_ordinal: f64,
    topic: &'a str,
    subscription_id: &'a str,
}

fn parse_delivery_kind(value: Option<&Value>) -> Option<TopicFrameDeliveryKind> {
    match value?.as_str()? {
        "initial" => Some(TopicFrameDeliveryKind::Initial),
        "online" => Some(TopicFrameDeliveryKind::Online),
        "recovery" => Some(TopicFrameDeliveryKind::Recovery),
        _ => None,
    }
}

fn candidate_header(wire: &TopicWireFrameCandidate) -> Header<'_> {
    match wire {
        TopicWireFrameCandidate::Complete(wire) => Header {
            delivery_kind: parse_delivery_kind(wire.delivery_kind.as_ref()),
            logical_frame_id: &wire.logical_frame_id,
            logical_frame_ordinal: wire.logical_frame_ordinal,
            topic: &wire.topic,
            subscription_id: &wire.subscription_id,
        },
        TopicWireFrameCandidate::Fragment(wire) => Header {
            delivery_kind: parse_delivery_kind(wire.delivery_kind.as_ref()),
            logical_frame_id: &wire.logical_frame_id,
            logical_frame_ordinal: wire.logical_frame_ordinal,
            topic: &wire.topic,
            subscription_id: &wire.subscription_id,
        },
    }
}

fn assembly_header(assembly: &FragmentAssembly) -> Header<'_> {
    Header {
        delivery_kind: Some(assembly.delivery_kind),
        logical_frame_id: &assembly.logical_frame_id,
        logical_frame_ordinal: assembly.logical_frame_ordinal,
        topic: &assembly.topic,
        subscription_id: &assembly.subscription_id,
    }
}

fn route_key(topic: &str, subscription_id: &str) -> String {
    format!("{topic}\0{subscription_id}")
}

fn frame_matches_envelope(frame: &Value, topic: &str, subscription_id: &str) -> bool {
    let Value::Object(value) = frame else {
        return false;
    };
    value.get("topic").and_then(Value::as_str) == Some(topic)
        && value.get("subscriptionId").and_then(Value::as_str) == Some(subscription_id)
}

fn hard_bound(value: Option<u64>, maximum: u64, name: &str) -> Result<u64, SharedError> {
    let resolved = value.unwrap_or(maximum);
    if resolved == 0 {
        return Err(SharedError::Error {
            name: "RangeError".to_string(),
            message: format!("{name} must be a positive finite number"),
        });
    }
    Ok(resolved.min(maximum))
}

static CRC32_HEX: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^[0-9a-f]{8}$", "u")
        .expect("the constant pattern is a valid JavaScript expression")
});

/// `Number.isSafeInteger`.
fn is_safe_integer(value: f64) -> bool {
    zc_json::number::is_safe_integer(value)
}

/// A fragment whose inner fields passed the shape check.
struct ValidatedFragment {
    fragment_index: f64,
    fragment_count: f64,
    logical_bytes: f64,
    checksum_algorithm: String,
    checksum_value: String,
    data_base64: String,
}

fn validated_fragment(wire: &super::wire::TopicWireFragmentCandidate) -> Option<ValidatedFragment> {
    if !wire.extra.is_empty() {
        return None;
    }
    let Some(Value::Object(checksum)) = &wire.checksum else {
        return None;
    };
    if checksum
        .keys()
        .any(|key| key != "algorithm" && key != "value")
    {
        return None;
    }
    Some(ValidatedFragment {
        fragment_index: wire.fragment_index.as_ref()?.as_f64()?,
        fragment_count: wire.fragment_count.as_ref()?.as_f64()?,
        logical_bytes: wire.logical_bytes.as_ref()?.as_f64()?,
        checksum_algorithm: checksum.get("algorithm")?.as_str()?.to_string(),
        checksum_value: checksum.get("value")?.as_str()?.to_string(),
        data_base64: wire.data_base64.as_ref()?.as_str()?.to_string(),
    })
}

fn is_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0
}

fn date_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// The incremental assembler of one connection.
pub struct TopicWireFrameAssembler<F> {
    frame_schema: Schema,
    assemblies: Vec<(String, FragmentAssembly)>,
    /// The monotonic ordinal tombstone per route; unlike a bounded id LRU it cannot evict and
    /// revive an old frame.
    settled_by_route: HashMap<String, SettledLogicalFrame>,
    staged_decoded_bytes: u64,
    max_assembly_bytes: u64,
    max_fragments: u64,
    max_concurrent_assemblies: u64,
    max_staged_decoded_bytes: u64,
    timeout_ms: u64,
    max_physical_frame_bytes: u64,
    frame: PhantomData<F>,
}

impl<F> std::fmt::Debug for TopicWireFrameAssembler<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TopicWireFrameAssembler")
            .field("assemblies", &self.assemblies.len())
            .field("staged_decoded_bytes", &self.staged_decoded_bytes)
            .finish_non_exhaustive()
    }
}

/// The statistics of an assembler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopicWireFrameAssemblerStats {
    /// Active assemblies.
    pub assemblies: usize,
    /// Staged decoded bytes.
    pub staged_decoded_bytes: u64,
}

impl<F: DeserializeOwned> TopicWireFrameAssembler<F> {
    /// An assembler validating complete frames with `frame_schema`.
    pub fn new(
        frame_schema: Schema,
        options: Option<TopicWireFrameAssemblerOptions>,
    ) -> Result<Self, SharedError> {
        let options = options.unwrap_or_default();
        Ok(TopicWireFrameAssembler {
            frame_schema,
            assemblies: Vec::new(),
            settled_by_route: HashMap::new(),
            staged_decoded_bytes: 0,
            max_assembly_bytes: hard_bound(
                options.max_assembly_bytes,
                PROTOCOL_V4_LIMITS.logical_frame_assembly_max_bytes,
                "maxAssemblyBytes",
            )?,
            max_fragments: hard_bound(
                options.max_fragments,
                PROTOCOL_V4_LIMITS.logical_frame_assembly_max_fragments,
                "maxFragments",
            )?,
            max_concurrent_assemblies: hard_bound(
                options.max_concurrent_assemblies,
                PROTOCOL_V4_LIMITS.logical_frame_assembly_max_concurrent,
                "maxConcurrentAssemblies",
            )?,
            max_staged_decoded_bytes: hard_bound(
                options.max_staged_decoded_bytes,
                PROTOCOL_V4_LIMITS.logical_frame_assembly_max_staged_bytes,
                "maxStagedDecodedBytes",
            )?,
            timeout_ms: hard_bound(
                options.timeout_ms,
                PROTOCOL_V4_LIMITS.logical_frame_assembly_timeout_ms,
                "timeoutMs",
            )?,
            max_physical_frame_bytes: hard_bound(
                options.max_physical_frame_bytes,
                PROTOCOL_V4_LIMITS.max_frame_bytes,
                "maxPhysicalFrameBytes",
            )?,
            frame: PhantomData,
        })
    }

    fn assembly(&self, key: &str) -> Option<&FragmentAssembly> {
        self.assemblies
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, assembly)| assembly)
    }

    fn parse_frame(&self, value: &Value) -> Option<F> {
        let parsed = self.frame_schema.safe_parse(value);
        parsed
            .data
            .filter(|_| parsed.success)
            .and_then(|data| zc_schema::typed::from_value(data).ok())
    }

    /// Accepts one physical candidate; returns the events it produced (timeouts first).
    pub fn accept(
        &mut self,
        wire: &TopicWireFrameCandidate,
        now: Option<i64>,
    ) -> Vec<TopicWireAssemblyEvent<F>> {
        let now = now.unwrap_or_else(date_now);
        let mut events = self.expire(Some(now));
        let header = candidate_header(wire);
        let key = route_key(header.topic, header.subscription_id);
        let ordinal = header.logical_frame_ordinal;
        let id = header.logical_frame_id.to_string();
        if !is_safe_integer(ordinal) || ordinal < 1.0 {
            events.push(fault(&header, "proto.frameAssemblyMetadataMismatch"));
            return events;
        }
        // The ordinal eviction check must come before the envelope / base64: a late old bad
        // fragment must not release the new frame being assembled.
        if let Some(settled) = self.settled_by_route.get(&key) {
            if ordinal < settled.logical_frame_ordinal {
                return events;
            }
            if ordinal == settled.logical_frame_ordinal {
                if id != settled.logical_frame_id {
                    events.push(fault(&header, "proto.frameAssemblyOrdinalConflict"));
                }
                return events;
            }
        }
        let delivery_kind = header.delivery_kind;
        if delivery_kind == Some(TopicFrameDeliveryKind::Recovery) {
            // accept() expires first and takes the current wire after. When the old online
            // assembly times out in the same call where the first recovery fragment arrives,
            // reporting the old fault to the consumer would close the route and lose the accepted
            // recovery fragment. The higher-ordinal authoritative recovery already replaced the
            // old assembly, so that old fault is filtered; a bad recovery still produces a typed
            // fault with the recovery kind later.
            events.retain(|event| match event {
                TopicWireAssemblyEvent::Fault { fault } => {
                    !(fault.topic == header.topic
                        && fault.subscription_id == header.subscription_id
                        && fault.logical_frame_ordinal < ordinal)
                }
                TopicWireAssemblyEvent::Complete { .. } => true,
            });
        }
        if let Some(current) = self.assembly(&key).cloned() {
            if ordinal < current.logical_frame_ordinal {
                return events;
            }
            if ordinal == current.logical_frame_ordinal {
                if id != current.logical_frame_id {
                    self.release(&key, &current);
                    self.settle(
                        &key,
                        &current.logical_frame_id,
                        current.logical_frame_ordinal,
                    );
                    events.push(fault(&header, "proto.frameAssemblyOrdinalConflict"));
                    return events;
                }
            } else {
                self.release(&key, &current);
                self.settle(
                    &key,
                    &current.logical_frame_id,
                    current.logical_frame_ordinal,
                );
                // A same-subscription recovery is the authoritative replacement of the incomplete
                // old frame; reporting the old online assembly as a fault of the same batch would
                // make the decoder fail closed and drop the complete recovery right behind it, and
                // the flight could never converge. Only an authoritative recovery may supersede
                // without a fault.
                if delivery_kind != Some(TopicFrameDeliveryKind::Recovery) {
                    events.push(fault(
                        &assembly_header(&current),
                        "proto.frameAssemblySuperseded",
                    ));
                }
            }
        }
        let Some(delivery_kind) = delivery_kind else {
            self.release_and_settle(&key, &id, ordinal);
            events.push(fault(&header, "proto.frameAssemblyMetadataMismatch"));
            return events;
        };
        match wire {
            TopicWireFrameCandidate::Complete(complete) => {
                let Some(frame) = complete
                    .frame
                    .as_ref()
                    .filter(|_| complete.extra.is_empty())
                else {
                    self.release_and_settle(&key, &id, ordinal);
                    events.push(fault(&header, "proto.frameAssemblyMetadataMismatch"));
                    return events;
                };
                if measure_topic_notification_envelope_bytes(wire).max_bytes
                    > self.max_physical_frame_bytes
                {
                    self.release_and_settle(&key, &id, ordinal);
                    events.push(fault(&header, "proto.frameEnvelopeTooLarge"));
                    return events;
                }
                if let Some(active) = self.assembly(&key).cloned() {
                    self.release(&key, &active);
                    self.settle(&key, &active.logical_frame_id, active.logical_frame_ordinal);
                    events.push(fault(
                        &assembly_header(&active),
                        "proto.frameAssemblyMetadataMismatch",
                    ));
                    return events;
                }
                let logical_bytes = zc_json::stringify::to_string(frame).len() as u64;
                if logical_bytes > self.max_assembly_bytes {
                    self.settle(&key, &id, ordinal);
                    events.push(fault(&header, "proto.frameAssemblyTooLarge"));
                    return events;
                }
                if !frame_matches_envelope(frame, header.topic, header.subscription_id) {
                    self.settle(&key, &id, ordinal);
                    events.push(fault(&header, "proto.frameAssemblyMetadataMismatch"));
                    return events;
                }
                let Some(parsed) = self.parse_frame(frame) else {
                    self.settle(&key, &id, ordinal);
                    events.push(fault(&header, WIRE_FAULT_INVALID_PAYLOAD));
                    return events;
                };
                self.settle(&key, &id, ordinal);
                events.push(TopicWireAssemblyEvent::Complete {
                    frame: parsed,
                    delivery_kind,
                });
                events
            }
            TopicWireFrameCandidate::Fragment(fragment) => {
                self.accept_fragment(events, wire, fragment, &key, delivery_kind, now)
            }
        }
    }

    fn accept_fragment(
        &mut self,
        mut events: Vec<TopicWireAssemblyEvent<F>>,
        wire: &TopicWireFrameCandidate,
        fragment: &super::wire::TopicWireFragmentCandidate,
        key: &str,
        delivery_kind: TopicFrameDeliveryKind,
        now: i64,
    ) -> Vec<TopicWireAssemblyEvent<F>> {
        let header = candidate_header(wire);
        let id = header.logical_frame_id.to_string();
        let ordinal = header.logical_frame_ordinal;
        let Some(valid) = validated_fragment(fragment) else {
            self.release_and_settle(key, &id, ordinal);
            events.push(fault(&header, "proto.frameAssemblyMetadataMismatch"));
            return events;
        };
        if measure_topic_notification_envelope_bytes(wire).max_bytes > self.max_physical_frame_bytes
        {
            self.release_and_settle(key, &id, ordinal);
            events.push(fault(&header, "proto.frameEnvelopeTooLarge"));
            return events;
        }
        if valid.fragment_count > self.max_fragments as f64 {
            self.release_and_settle(key, &id, ordinal);
            events.push(fault(&header, "proto.frameFragmentCountExceeded"));
            return events;
        }
        if valid.logical_bytes > self.max_assembly_bytes as f64 {
            self.release_and_settle(key, &id, ordinal);
            events.push(fault(&header, "proto.frameAssemblyTooLarge"));
            return events;
        }
        if !is_integer(valid.fragment_count)
            || valid.fragment_count < 1.0
            || !is_integer(valid.fragment_index)
            || valid.fragment_index < 0.0
            || valid.fragment_index >= valid.fragment_count
            || !is_integer(valid.logical_bytes)
            || valid.logical_bytes < 1.0
            || valid.fragment_count > valid.logical_bytes
            || valid.checksum_algorithm != "crc32"
            || !CRC32_HEX.is_match(&valid.checksum_value)
        {
            self.release_and_settle(key, &id, ordinal);
            events.push(fault(&header, "proto.frameAssemblyMetadataMismatch"));
            return events;
        }
        let Some(decoded) = decode_wire_base64(&valid.data_base64) else {
            self.release_and_settle(key, &id, ordinal);
            events.push(fault(&header, "proto.frameAssemblyInvalidBase64"));
            return events;
        };
        let fragment_count = valid.fragment_count as usize;
        let fragment_index = valid.fragment_index as usize;
        let logical_bytes = valid.logical_bytes as u64;
        let decoded_len = decoded.len() as u64;
        if let Some(existing) = self.assembly(key).cloned() {
            if existing.fragment_count != fragment_count
                || existing.delivery_kind != delivery_kind
                || existing.logical_bytes != logical_bytes
                || valid.checksum_algorithm != "crc32"
                || existing.checksum_value != valid.checksum_value
            {
                self.release(key, &existing);
                self.settle(
                    key,
                    &existing.logical_frame_id,
                    existing.logical_frame_ordinal,
                );
                events.push(fault(&header, "proto.frameAssemblyMetadataMismatch"));
                return events;
            }
        } else {
            if self.assemblies.len() as u64 >= self.max_concurrent_assemblies {
                self.settle(key, &id, ordinal);
                events.push(fault(&header, "proto.frameAssemblyConcurrentLimit"));
                return events;
            }
            if self.staged_decoded_bytes + decoded_len > self.max_staged_decoded_bytes {
                self.settle(key, &id, ordinal);
                events.push(fault(&header, "proto.frameAssemblyBudgetExceeded"));
                return events;
            }
            self.assemblies.push((
                key.to_string(),
                FragmentAssembly {
                    delivery_kind,
                    logical_frame_id: id.clone(),
                    logical_frame_ordinal: ordinal,
                    topic: header.topic.to_string(),
                    subscription_id: header.subscription_id.to_string(),
                    fragment_count,
                    logical_bytes,
                    checksum_value: valid.checksum_value.clone(),
                    fragments: vec![None; fragment_count],
                    received_count: 0,
                    decoded_bytes: 0,
                    first_seen_at: now,
                },
            ));
        }
        let Some(assembly) = self.assembly(key).cloned() else {
            return events;
        };
        if let Some(previous) = &assembly.fragments[fragment_index] {
            if *previous != decoded {
                self.release(key, &assembly);
                self.settle(
                    key,
                    &assembly.logical_frame_id,
                    assembly.logical_frame_ordinal,
                );
                events.push(fault(&header, "proto.frameAssemblyFragmentConflict"));
            }
            return events;
        }
        if self.staged_decoded_bytes + decoded_len > self.max_staged_decoded_bytes {
            self.release(key, &assembly);
            self.settle(
                key,
                &assembly.logical_frame_id,
                assembly.logical_frame_ordinal,
            );
            events.push(fault(&header, "proto.frameAssemblyBudgetExceeded"));
            return events;
        }
        if assembly.decoded_bytes + decoded_len > assembly.logical_bytes {
            self.release(key, &assembly);
            self.settle(
                key,
                &assembly.logical_frame_id,
                assembly.logical_frame_ordinal,
            );
            events.push(fault(&header, "proto.frameAssemblyLengthMismatch"));
            return events;
        }
        self.staged_decoded_bytes += decoded_len;
        let complete = {
            let Some((_, stored)) = self
                .assemblies
                .iter_mut()
                .find(|(candidate, _)| candidate == key)
            else {
                return events;
            };
            stored.fragments[fragment_index] = Some(decoded);
            stored.received_count += 1;
            stored.decoded_bytes += decoded_len;
            if stored.received_count != stored.fragment_count {
                return events;
            }
            stored.clone()
        };
        self.release(key, &complete);
        let assembly_fault = |reason: &str| fault(&assembly_header(&complete), reason);
        if complete.decoded_bytes != complete.logical_bytes {
            self.settle(
                key,
                &complete.logical_frame_id,
                complete.logical_frame_ordinal,
            );
            events.push(assembly_fault("proto.frameAssemblyLengthMismatch"));
            return events;
        }
        let mut logical = Vec::with_capacity(complete.decoded_bytes as usize);
        for fragment in &complete.fragments {
            let Some(fragment) = fragment else {
                self.settle(
                    key,
                    &complete.logical_frame_id,
                    complete.logical_frame_ordinal,
                );
                events.push(assembly_fault("proto.frameAssemblyLengthMismatch"));
                return events;
            };
            logical.extend_from_slice(fragment);
        }
        self.settle(
            key,
            &complete.logical_frame_id,
            complete.logical_frame_ordinal,
        );
        if crc32_wire_bytes(&logical) != complete.checksum_value {
            events.push(assembly_fault("proto.frameAssemblyChecksumMismatch"));
            return events;
        }
        // `new TextDecoder("utf-8", { fatal: true })` rejects invalid UTF-8 and drops a leading
        // byte order mark.
        let Ok(json) = String::from_utf8(logical) else {
            events.push(assembly_fault("proto.frameAssemblyInvalidUtf8"));
            return events;
        };
        let text = json.strip_prefix('\u{feff}').unwrap_or(&json);
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            events.push(assembly_fault("proto.frameAssemblyInvalidJson"));
            return events;
        };
        if !frame_matches_envelope(&value, &complete.topic, &complete.subscription_id) {
            events.push(assembly_fault("proto.frameAssemblyMetadataMismatch"));
            return events;
        }
        let Some(parsed) = self.parse_frame(&value) else {
            events.push(assembly_fault(WIRE_FAULT_INVALID_PAYLOAD));
            return events;
        };
        events.push(TopicWireAssemblyEvent::Complete {
            frame: parsed,
            delivery_kind: complete.delivery_kind,
        });
        events
    }

    /// Times out every assembly older than the timeout.
    pub fn expire(&mut self, now: Option<i64>) -> Vec<TopicWireAssemblyEvent<F>> {
        let now = now.unwrap_or_else(date_now);
        let expired: Vec<(String, FragmentAssembly)> = self
            .assemblies
            .iter()
            .filter(|(_, assembly)| now - assembly.first_seen_at >= self.timeout_ms as i64)
            .cloned()
            .collect();
        expired
            .into_iter()
            .map(|(key, assembly)| {
                self.release(&key, &assembly);
                self.settle(
                    &key,
                    &assembly.logical_frame_id,
                    assembly.logical_frame_ordinal,
                );
                fault(&assembly_header(&assembly), "proto.frameAssemblyTimedOut")
            })
            .collect()
    }

    /// Drops the active assembly and the tombstone of a route.
    pub fn discard(&mut self, topic: &str, subscription_id: &str) {
        let key = route_key(topic, subscription_id);
        if let Some(assembly) = self.assembly(&key).cloned() {
            self.release(&key, &assembly);
        }
        self.settled_by_route.remove(&key);
    }

    /// After a fault, releases the active bytes of the route but keeps the ordinal tombstone so
    /// an old replay cannot come back to life.
    pub fn abort(&mut self, topic: &str, subscription_id: &str) {
        let key = route_key(topic, subscription_id);
        let Some(assembly) = self.assembly(&key).cloned() else {
            return;
        };
        self.release(&key, &assembly);
        self.settle(
            &key,
            &assembly.logical_frame_id,
            assembly.logical_frame_ordinal,
        );
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.assemblies.clear();
        self.settled_by_route.clear();
        self.staged_decoded_bytes = 0;
    }

    /// The statistics.
    pub fn get_stats(&self) -> TopicWireFrameAssemblerStats {
        TopicWireFrameAssemblerStats {
            assemblies: self.assemblies.len(),
            staged_decoded_bytes: self.staged_decoded_bytes,
        }
    }

    /// When the next assembly times out, if any.
    pub fn next_expiry_at(&self) -> Option<i64> {
        self.assemblies
            .iter()
            .map(|(_, assembly)| assembly.first_seen_at + self.timeout_ms as i64)
            .min()
    }

    fn release(&mut self, key: &str, assembly: &FragmentAssembly) {
        let Some(position) = self.assemblies.iter().position(|(candidate, stored)| {
            candidate == key
                && stored.logical_frame_id == assembly.logical_frame_id
                && stored.logical_frame_ordinal == assembly.logical_frame_ordinal
        }) else {
            return;
        };
        let (_, removed) = self.assemblies.remove(position);
        self.staged_decoded_bytes = self
            .staged_decoded_bytes
            .saturating_sub(removed.decoded_bytes);
    }

    fn settle(&mut self, key: &str, logical_frame_id: &str, logical_frame_ordinal: f64) {
        if let Some(previous) = self.settled_by_route.get(key)
            && previous.logical_frame_ordinal > logical_frame_ordinal
        {
            return;
        }
        self.settled_by_route.insert(
            key.to_string(),
            SettledLogicalFrame {
                logical_frame_id: logical_frame_id.to_string(),
                logical_frame_ordinal,
            },
        );
    }

    fn release_and_settle(&mut self, key: &str, logical_frame_id: &str, ordinal: f64) {
        if let Some(active) = self.assembly(key).cloned()
            && active.logical_frame_ordinal == ordinal
            && active.logical_frame_id == logical_frame_id
        {
            self.release(key, &active);
        }
        self.settle(key, logical_frame_id, ordinal);
    }
}

fn fault<F>(source: &Header<'_>, reason_code: &str) -> TopicWireAssemblyEvent<F> {
    TopicWireAssemblyEvent::Fault {
        fault: TopicWireAssemblyFault {
            delivery_kind: source.delivery_kind,
            reason_code: reason_code.to_string(),
            logical_frame_id: source.logical_frame_id.to_string(),
            logical_frame_ordinal: source.logical_frame_ordinal,
            topic: source.topic.to_string(),
            subscription_id: source.subscription_id.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::zcode_protocol_v4::wire::TopicWireFrame;
    use crate::zcode_protocol_v4::wire_codec::{
        EncodeTopicWireFramesOptions, encode_topic_wire_frames, utf8_json_byte_length,
    };

    fn schema() -> Schema {
        zc_schema::object([
            ("topic", zc_schema::string()),
            ("subscriptionId", zc_schema::string()),
            ("body", zc_schema::string()),
        ])
    }

    fn wires(frame: &Value, max: u64, ordinal: u64) -> Vec<TopicWireFrameCandidate> {
        let measure = |wire: &TopicWireFrame<Value>| utf8_json_byte_length(wire);
        let options = EncodeTopicWireFramesOptions {
            delivery_kind: TopicFrameDeliveryKind::Online,
            topic: "t".to_string(),
            subscription_id: "s".to_string(),
            logical_frame_id: format!("f{ordinal}"),
            logical_frame_ordinal: ordinal,
            max_physical_frame_bytes: Some(max),
            max_assembly_bytes: None,
            measure_physical_frame_bytes: &measure,
        };
        encode_topic_wire_frames(frame, &options)
            .expect("encodes")
            .into_iter()
            .map(|wire| {
                serde_json::from_value(serde_json::to_value(wire).expect("serializes"))
                    .expect("candidate")
            })
            .collect()
    }

    #[test]
    fn assembles_fragments_and_tombstones_old_ordinals() {
        let frame = json!({"topic": "t", "subscriptionId": "s", "body": "x".repeat(400)});
        let mut assembler =
            TopicWireFrameAssembler::<Value>::new(schema(), None).expect("valid limits");
        let fragments = wires(&frame, 300, 1);
        assert!(fragments.len() > 1);
        let mut completed = Vec::new();
        for wire in &fragments {
            completed.extend(assembler.accept(wire, Some(0)));
        }
        assert_eq!(
            completed,
            vec![TopicWireAssemblyEvent::Complete {
                frame: frame.clone(),
                delivery_kind: TopicFrameDeliveryKind::Online,
            }]
        );
        assert_eq!(assembler.get_stats().staged_decoded_bytes, 0);
        assert!(assembler.accept(&fragments[0], Some(1)).is_empty());
        let small = json!({"topic": "t", "subscriptionId": "s", "body": "b"});
        let complete = wires(&small, 100_000, 2);
        assert!(matches!(
            assembler.accept(&complete[0], Some(2)).as_slice(),
            [TopicWireAssemblyEvent::Complete { .. }]
        ));
    }

    #[test]
    fn times_out_and_rejects_bad_limits() {
        let frame = json!({"topic": "t", "subscriptionId": "s", "body": "y".repeat(400)});
        let mut assembler = TopicWireFrameAssembler::<Value>::new(
            schema(),
            Some(TopicWireFrameAssemblerOptions {
                timeout_ms: Some(10),
                ..Default::default()
            }),
        )
        .expect("valid limits");
        let fragments = wires(&frame, 300, 1);
        assert!(assembler.accept(&fragments[0], Some(0)).is_empty());
        assert_eq!(assembler.next_expiry_at(), Some(10));
        let expired = assembler.expire(Some(10));
        assert!(matches!(
            expired.as_slice(),
            [TopicWireAssemblyEvent::Fault { fault }]
                if fault.reason_code == "proto.frameAssemblyTimedOut"
        ));
        let error = TopicWireFrameAssembler::<Value>::new(
            schema(),
            Some(TopicWireFrameAssemblerOptions {
                max_fragments: Some(0),
                ..Default::default()
            }),
        )
        .expect_err("zero is invalid");
        assert!(
            error
                .to_string()
                .contains("maxFragments must be a positive finite number")
        );
    }
}
