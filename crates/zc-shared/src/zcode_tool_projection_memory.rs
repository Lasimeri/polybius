//! Port of `packages/shared/src/zcode-tool-projection-memory.ts`: the per-tool-call memory a
//! projection keeps between events (the complete input, the streaming input state, the tool
//! name).
//!
//! Differences from the TypeScript: the maps are `HashMap`s owned by the memory (iteration
//! order is never observed); `payload.input` absent and `payload.input === undefined` are both
//! a missing key of the JSON object, and `input: null` counts as present.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::streaming_tool_input_preview::ZCodeStreamingToolInputState;

/// What a projection remembers per tool call id.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ZCodeToolProjectionMemory {
    /// The complete inputs.
    pub complete_tool_input_by_id: Option<HashMap<String, Value>>,
    /// The streaming input states.
    pub streaming_tool_input_by_id: Option<HashMap<String, ZCodeStreamingToolInputState>>,
    /// The tool names.
    pub tool_name_by_id: Option<HashMap<String, String>>,
}

/// The projected metadata of a tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct ZCodeToolProjectionMetadata {
    /// Whether an input is known.
    pub has_input: bool,
    /// The input.
    pub input: Option<Value>,
    /// The tool name.
    pub tool_name: Option<String>,
}

/// `createZCodeToolProjectionMemory`.
pub fn create_zcode_tool_projection_memory() -> ZCodeToolProjectionMemory {
    ZCodeToolProjectionMemory {
        complete_tool_input_by_id: Some(HashMap::new()),
        streaming_tool_input_by_id: Some(HashMap::new()),
        tool_name_by_id: Some(HashMap::new()),
    }
}

/// `ensureZCodeToolProjectionMemory`: fills in the missing maps.
pub fn ensure_zcode_tool_projection_memory(
    memory: &mut ZCodeToolProjectionMemory,
) -> &mut ZCodeToolProjectionMemory {
    memory
        .complete_tool_input_by_id
        .get_or_insert_with(HashMap::new);
    memory
        .streaming_tool_input_by_id
        .get_or_insert_with(HashMap::new);
    memory.tool_name_by_id.get_or_insert_with(HashMap::new);
    memory
}

/// `resolveZCodeToolProjectionMetadata`.
pub fn resolve_zcode_tool_projection_metadata(
    payload: &Map<String, Value>,
    tool_id: &str,
    memory: &mut ZCodeToolProjectionMemory,
) -> ZCodeToolProjectionMetadata {
    let tool_name = read_non_empty_string(payload.get("toolName")).or_else(|| {
        memory
            .tool_name_by_id
            .as_ref()
            .and_then(|names| names.get(tool_id).cloned())
    });
    if let Some(tool_name) = &tool_name
        && let Some(names) = memory.tool_name_by_id.as_mut()
    {
        names.insert(tool_id.to_string(), tool_name.clone());
    }

    if let Some(input) = payload.get("input") {
        return ZCodeToolProjectionMetadata {
            has_input: true,
            input: Some(input.clone()),
            tool_name,
        };
    }

    if let Some(input) = memory
        .complete_tool_input_by_id
        .as_ref()
        .and_then(|inputs| inputs.get(tool_id))
    {
        return ZCodeToolProjectionMetadata {
            has_input: true,
            input: Some(input.clone()),
            tool_name,
        };
    }

    ZCodeToolProjectionMetadata {
        has_input: false,
        input: None,
        tool_name,
    }
}

/// `finalizeZCodeToolProjectionInput`: stores the complete input and releases the raw
/// streaming text.
pub fn finalize_zcode_tool_projection_input(
    tool_id: &str,
    input: Value,
    memory: &mut ZCodeToolProjectionMemory,
) {
    memory
        .complete_tool_input_by_id
        .get_or_insert_with(HashMap::new)
        .insert(tool_id.to_string(), input);
    if let Some(streaming_state) = memory
        .streaming_tool_input_by_id
        .as_mut()
        .and_then(|states| states.get_mut(tool_id))
    {
        streaming_state.last_preview_raw_input_length =
            Some(zc_json::utf16::len(&streaming_state.raw_input) as u64);
        streaming_state.raw_input = String::new();
    }
}

/// `forgetZCodeToolProjectionMetadata`.
pub fn forget_zcode_tool_projection_metadata(
    tool_id: &str,
    memory: &mut ZCodeToolProjectionMemory,
) {
    if let Some(inputs) = memory.complete_tool_input_by_id.as_mut() {
        inputs.remove(tool_id);
    }
    if let Some(states) = memory.streaming_tool_input_by_id.as_mut() {
        states.remove(tool_id);
    }
    if let Some(names) = memory.tool_name_by_id.as_mut() {
        names.remove(tool_id);
    }
}

fn read_non_empty_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn remembers_names_and_inputs() {
        let mut memory = create_zcode_tool_projection_memory();
        let first = resolve_zcode_tool_projection_metadata(
            json!({"toolName": "Bash"}).as_object().expect("object"),
            "t1",
            &mut memory,
        );
        assert!(!first.has_input);
        assert_eq!(first.tool_name.as_deref(), Some("Bash"));
        memory
            .streaming_tool_input_by_id
            .as_mut()
            .expect("map")
            .insert(
                "t1".to_string(),
                ZCodeStreamingToolInputState {
                    delta_count: None,
                    last_preview_at: None,
                    last_preview_raw_input_length: None,
                    raw_input: "{\"a\":".to_string(),
                },
            );
        finalize_zcode_tool_projection_input("t1", json!({"a": 1}), &mut memory);
        let state = &memory.streaming_tool_input_by_id.as_ref().expect("map")["t1"];
        assert_eq!(state.last_preview_raw_input_length, Some(5));
        assert_eq!(state.raw_input, "");
        let second = resolve_zcode_tool_projection_metadata(&Map::new(), "t1", &mut memory);
        assert!(second.has_input);
        assert_eq!(second.input, Some(json!({"a": 1})));
        assert_eq!(second.tool_name.as_deref(), Some("Bash"));
        forget_zcode_tool_projection_metadata("t1", &mut memory);
        let third = resolve_zcode_tool_projection_metadata(&Map::new(), "t1", &mut memory);
        assert!(!third.has_input);
        assert_eq!(third.tool_name, None);
        let mut empty = ZCodeToolProjectionMemory::default();
        ensure_zcode_tool_projection_memory(&mut empty);
        assert_eq!(empty, create_zcode_tool_projection_memory());
    }
}
