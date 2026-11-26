//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/shared.ts`: shared types used across
//! the protocol (branded ids and their factories, interaction request origins).
//!
//! Differences from the TypeScript:
//! - The branded id types (`string & { __brand: "SessionId" }`) are aliases of `String`. The
//!   brand exists only for the TypeScript type checker, and the code uses `SessionId | string`
//!   almost everywhere, which an alias keeps assignable both ways.
//! - `crypto.randomUUID()` is `zc_shared::uuid::create_uuid()`; `Date.now()` in the sortable id
//!   segment reads the system clock (these factories take no clock in the TypeScript either).

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub type SessionId = String;
pub type TurnId = String;
pub type EventId = String;
pub type TraceId = String;
pub type QueryId = String;
pub type ToolCallId = String;
pub type MessageId = String;
pub type PartId = String;
pub type InputHistoryId = String;
pub type ProjectId = String;
pub type WorkspaceId = String;

/// The `kind: "subagent"` discriminator of [`SubagentInteractionRequestOrigin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SubagentInteractionRequestOriginKind {
    /// `"subagent"`
    #[default]
    #[serde(rename = "subagent")]
    Subagent,
}

/// An interaction request (a permission prompt, a question) raised inside a subagent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentInteractionRequestOrigin {
    pub kind: SubagentInteractionRequestOriginKind,
    pub agent_id: String,
    pub agent_type: String,
    pub child_session_id: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_turn_id: Option<TurnId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub parent_session_id: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<ToolCallId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_turn_id: Option<TurnId>,
}

pub type InteractionRequestOrigin = SubagentInteractionRequestOrigin;

/// `createSessionId(id?)`: `sess_` plus `id` or a random UUID.
pub fn create_session_id(id: Option<&str>) -> SessionId {
    format!("sess_{}", id_or_uuid(id))
}

/// `createTurnId(id?)`: `turn_` plus `id` or a random UUID.
pub fn create_turn_id(id: Option<&str>) -> TurnId {
    format!("turn_{}", id_or_uuid(id))
}

/// `createEventId(id?)`: `evt_` plus `id` or a random UUID.
pub fn create_event_id(id: Option<&str>) -> EventId {
    format!("evt_{}", id_or_uuid(id))
}

/// `createTraceId()`: a random UUID.
pub fn create_trace_id() -> TraceId {
    zc_shared::uuid::create_uuid()
}

/// `createQueryId(id?)`: `query_` plus `id` or a random UUID.
pub fn create_query_id(id: Option<&str>) -> QueryId {
    format!("query_{}", id_or_uuid(id))
}

/// `createToolCallId(id?)`: `tool_` plus `id` or a random UUID.
pub fn create_tool_call_id(id: Option<&str>) -> ToolCallId {
    format!("tool_{}", id_or_uuid(id))
}

/// `createMessageId(id?)`: `msg_` plus `id` or a sortable segment.
pub fn create_message_id(id: Option<&str>) -> MessageId {
    format!("msg_{}", id_or_sortable(id))
}

/// `createPartId(id?)`: `part_` plus `id` or a sortable segment.
pub fn create_part_id(id: Option<&str>) -> PartId {
    format!("part_{}", id_or_sortable(id))
}

/// `createInputHistoryId(id?)`: `input_` plus `id` or a sortable segment.
pub fn create_input_history_id(id: Option<&str>) -> InputHistoryId {
    format!("input_{}", id_or_sortable(id))
}

/// `createProjectId(id?)`: `proj_` plus `id` or a random UUID.
pub fn create_project_id(id: Option<&str>) -> ProjectId {
    format!("proj_{}", id_or_uuid(id))
}

/// `createWorkspaceId(id?)`: `ws_` plus `id` or a random UUID.
pub fn create_workspace_id(id: Option<&str>) -> WorkspaceId {
    format!("ws_{}", id_or_uuid(id))
}

/// `id ?? crypto.randomUUID()`.
fn id_or_uuid(id: Option<&str>) -> String {
    match id {
        Some(id) => id.to_string(),
        None => zc_shared::uuid::create_uuid(),
    }
}

/// `id ?? createSortableIdSegment()`.
fn id_or_sortable(id: Option<&str>) -> String {
    match id {
        Some(id) => id.to_string(),
        None => create_sortable_id_segment(),
    }
}

/// `createSortableIdSegment()`: the current time in base 36, an underscore and a random UUID, so
/// ids created later sort after earlier ones (while the base-36 width stays the same).
fn create_sortable_id_segment() -> String {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0);
    sortable_id_segment(now_ms, &zc_shared::uuid::create_uuid())
}

/// `${now.toString(36)}_${uuid}`.
fn sortable_id_segment(now_ms: u64, uuid: &str) -> String {
    format!("{}_{uuid}", to_base36(now_ms))
}

/// `n.toString(36)` for a non-negative integer: lowercase digits, no padding.
fn to_base36(mut n: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[usize::try_from(n % 36).unwrap_or(0)]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).expect("base-36 digits are ASCII")
}

/// True for a canonical array index (`"0"`, `"17"`, not `"01"`), which a JavaScript object
/// enumerates before every other key, in numeric order.
fn is_array_index(key: &str) -> bool {
    match key.as_bytes() {
        [b'0'] => true,
        [first, rest @ ..] if (b'1'..=b'9').contains(first) => {
            rest.iter().all(u8::is_ascii_digit) && key.parse::<u32>().is_ok_and(|n| n != u32::MAX)
        }
        _ => false,
    }
}

/// A `Record<string, T>` with JavaScript key order: canonical array-index keys first in numeric
/// order, then the other keys in insertion order (an existing key keeps its place). It reads and
/// writes as a JSON object, so name-keyed records that are serialized, sent to the model or
/// written to disk keep the order the TypeScript produces (a `BTreeMap` would sort them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsRecord<T>(Vec<(String, T)>);

impl<T> Default for JsRecord<T> {
    fn default() -> Self {
        JsRecord(Vec::new())
    }
}

impl<T> JsRecord<T> {
    /// An empty record.
    pub fn new() -> Self {
        JsRecord(Vec::new())
    }

    /// The value of `key`.
    pub fn get(&self, key: &str) -> Option<&T> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// The value of `key`, mutable.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut T> {
        self.0
            .iter_mut()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// Whether `key` is present.
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// `record[key] = value`; returns the previous value.
    pub fn insert(&mut self, key: impl Into<String>, value: T) -> Option<T> {
        let key = key.into();
        if let Some(slot) = self.get_mut(&key) {
            return Some(std::mem::replace(slot, value));
        }
        let position = if is_array_index(&key) {
            let number: u32 = key.parse().unwrap_or(u32::MAX);
            self.0
                .iter()
                .position(|(name, _)| {
                    !is_array_index(name) || name.parse::<u32>().unwrap_or(u32::MAX) > number
                })
                .unwrap_or(self.0.len())
        } else {
            self.0.len()
        };
        self.0.insert(position, (key, value));
        None
    }

    /// `delete record[key]`; returns the removed value.
    pub fn remove(&mut self, key: &str) -> Option<T> {
        let position = self.0.iter().position(|(name, _)| name == key)?;
        Some(self.0.remove(position).1)
    }

    /// The keys in order (`Object.keys`).
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.iter().map(|(name, _)| name)
    }

    /// The values in order (`Object.values`).
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.0.iter().map(|(_, value)| value)
    }

    /// The pairs in order (`Object.entries`).
    pub fn iter(&self) -> impl Iterator<Item = (&String, &T)> {
        self.0.iter().map(|(name, value)| (name, value))
    }

    /// The pairs in order, values mutable.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&String, &mut T)> {
        self.0.iter_mut().map(|(name, value)| (&*name, value))
    }

    /// The number of keys.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// True when there is no key.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<T> FromIterator<(String, T)> for JsRecord<T> {
    fn from_iter<I: IntoIterator<Item = (String, T)>>(iter: I) -> Self {
        let mut record = JsRecord::new();
        for (key, value) in iter {
            record.insert(key, value);
        }
        record
    }
}

impl<T> IntoIterator for JsRecord<T> {
    type Item = (String, T);
    type IntoIter = std::vec::IntoIter<(String, T)>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<T: Serialize> Serialize for JsRecord<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for JsRecord<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RecordVisitor<T>(std::marker::PhantomData<T>);

        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for RecordVisitor<T> {
            type Value = JsRecord<T>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut access: A,
            ) -> Result<Self::Value, A::Error> {
                let mut record = JsRecord::new();
                while let Some((key, value)) = access.next_entry::<String, T>()? {
                    record.insert(key, value);
                }
                Ok(record)
            }
        }

        deserializer.deserialize_map(RecordVisitor(std::marker::PhantomData))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn factories_prefix_a_given_id() {
        let cases = [
            (create_session_id(Some("a")), "sess_a"),
            (create_turn_id(Some("a")), "turn_a"),
            (create_event_id(Some("a")), "evt_a"),
            (create_query_id(Some("a")), "query_a"),
            (create_tool_call_id(Some("a")), "tool_a"),
            (create_message_id(Some("a")), "msg_a"),
            (create_part_id(Some("a")), "part_a"),
            (create_input_history_id(Some("a")), "input_a"),
            (create_project_id(Some("a")), "proj_a"),
            (create_workspace_id(Some("a")), "ws_a"),
        ];
        for (made, expected) in cases {
            assert_eq!(made, expected);
        }
    }

    #[test]
    fn factories_without_an_id_use_a_uuid_or_a_sortable_segment() {
        let session = create_session_id(None);
        assert!(session.starts_with("sess_"));
        assert_eq!(session.len(), "sess_".len() + 36);
        assert_eq!(create_trace_id().len(), 36);
        assert_ne!(create_tool_call_id(None), create_tool_call_id(None));
        let message = create_message_id(None);
        let segment = message.strip_prefix("msg_").expect("prefixed");
        let (time, uuid) = segment.split_once('_').expect("time, underscore, uuid");
        assert!(
            time.bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
        );
        assert_eq!(uuid.len(), 36);
    }

    #[test]
    fn the_sortable_segment_is_base36_time_then_the_uuid() {
        // (1767225600000).toString(36) in JavaScript.
        assert_eq!(sortable_id_segment(1_767_225_600_000, "u"), "mjuohs00_u");
        assert_eq!(to_base36(0), "0");
        assert_eq!(to_base36(35), "z");
        assert_eq!(to_base36(36), "10");
    }

    #[test]
    fn the_subagent_origin_crosses_json_with_its_kind() {
        let origin: InteractionRequestOrigin = serde_json::from_value(json!({
            "kind": "subagent",
            "agentId": "a1",
            "agentType": "explore",
            "childSessionId": "sess_c",
            "parentSessionId": "sess_p",
            "parentToolCallId": "tool_1"
        }))
        .expect("deserializes");
        assert_eq!(origin.parent_tool_call_id.as_deref(), Some("tool_1"));
        assert_eq!(
            serde_json::to_string(&origin).expect("serializes"),
            r#"{"kind":"subagent","agentId":"a1","agentType":"explore","childSessionId":"sess_c","parentSessionId":"sess_p","parentToolCallId":"tool_1"}"#
        );
        assert!(
            serde_json::from_value::<InteractionRequestOrigin>(json!({
                "kind": "user",
                "agentId": "a1",
                "agentType": "explore",
                "childSessionId": "c",
                "parentSessionId": "p"
            }))
            .is_err()
        );
    }

    #[test]
    fn js_records_keep_javascript_key_order() {
        let record: JsRecord<i64> =
            serde_json::from_value(json!({"b": 1, "a": 2, "10": 3, "2": 4}))
                .expect("an object decodes");
        assert_eq!(
            serde_json::to_string(&record).expect("a record encodes"),
            r#"{"2":4,"10":3,"b":1,"a":2}"#
        );
        let mut record = record;
        assert_eq!(record.insert("a", 5), Some(2));
        record.insert("1", 6);
        record.insert("01", 7);
        assert_eq!(record.remove("b"), Some(1));
        assert_eq!(
            record.keys().map(String::as_str).collect::<Vec<_>>(),
            ["1", "2", "10", "a", "01"]
        );
    }
}
