//! Port of `packages/shared/src/memory.ts`: the stored memory text and its configuration.

use serde::{Deserialize, Serialize};

/// A memory: its text and whether it is in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// The memory text.
    pub content: String,
    /// Whether the memory is in use.
    pub enabled: bool,
}

/// The configuration of a memory; a missing `enabled` leaves the decision to the reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryConfig {
    /// The memory text.
    pub content: String,
    /// Whether the memory is in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn memory_round_trips_in_declaration_order() {
        let value = json!({"content": "remember", "enabled": true});
        let memory: Memory = serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(
            memory,
            Memory {
                content: "remember".to_owned(),
                enabled: true
            }
        );
        assert_eq!(
            zc_json::stringify::stringify(&memory).expect("serializes"),
            zc_json::stringify::to_string(&value)
        );
    }

    #[test]
    fn memory_requires_both_fields() {
        assert!(serde_json::from_value::<Memory>(json!({"content": "a"})).is_err());
        assert!(serde_json::from_value::<Memory>(json!({"enabled": false})).is_err());
    }

    #[test]
    fn config_leaves_a_missing_enabled_out() {
        let config: MemoryConfig =
            serde_json::from_value(json!({"content": "a"})).expect("deserializes");
        assert_eq!(config.enabled, None);
        assert_eq!(
            zc_json::stringify::stringify(&config).expect("serializes"),
            r#"{"content":"a"}"#
        );
        let config: MemoryConfig =
            serde_json::from_value(json!({"content": "a", "enabled": false}))
                .expect("deserializes");
        assert_eq!(
            zc_json::stringify::stringify(&config).expect("serializes"),
            r#"{"content":"a","enabled":false}"#
        );
    }
}
