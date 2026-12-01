//! Port of `apps/zcode-cli/packages/core/src/agent/agent-listing-metadata.ts`: the persisted delta
//! of the agent listing. A restored history trusts only this structured record, never the
//! natural-language text, to know which agent types were announced.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `AgentListingDelta`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentListingDelta {
    /// The types announced by this delta.
    pub added_types: Vec<String>,
    /// Their listing lines.
    pub added_lines: Vec<String>,
    /// The types no longer available.
    pub removed_types: Vec<String>,
    /// The first listing of the conversation.
    pub is_initial: bool,
    /// Whether the concurrency note follows a first listing.
    pub show_concurrency_note: bool,
}

/// `parseAgentListingDelta`: the delta when `value` is a well-formed one (string arrays, booleans,
/// one line per added type, no duplicates, no type both added and removed).
pub fn parse_agent_listing_delta(value: &Value) -> Option<AgentListingDelta> {
    let object = value.as_object()?;
    let strings = |key: &str| -> Option<Vec<String>> {
        object
            .get(key)?
            .as_array()?
            .iter()
            .map(|item| item.as_str().map(str::to_string))
            .collect()
    };
    let added_types = strings("addedTypes")?;
    let added_lines = strings("addedLines")?;
    let removed_types = strings("removedTypes")?;
    let is_initial = object.get("isInitial")?.as_bool()?;
    let show_concurrency_note = object.get("showConcurrencyNote")?.as_bool()?;
    let unique = |list: &[String]| list.iter().collect::<HashSet<_>>().len() == list.len();
    if added_types.len() != added_lines.len()
        || !unique(&added_types)
        || !unique(&removed_types)
        || added_types.iter().any(|name| removed_types.contains(name))
    {
        return None;
    }
    Some(AgentListingDelta {
        added_types,
        added_lines,
        removed_types,
        is_initial,
        show_concurrency_note,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_well_formed_deltas_are_read() {
        let good = json!({
            "addedTypes": ["Explore"], "addedLines": ["- Explore: x"], "removedTypes": ["old"],
            "isInitial": false, "showConcurrencyNote": true
        });
        let delta = parse_agent_listing_delta(&good).expect("well formed");
        assert_eq!(serde_json::to_value(&delta).expect("serializes"), good);
        let bad = [
            json!([]),
            json!({"addedTypes": ["a"], "addedLines": [], "removedTypes": [], "isInitial": true, "showConcurrencyNote": true}),
            json!({"addedTypes": ["a", "a"], "addedLines": ["1", "2"], "removedTypes": [], "isInitial": true, "showConcurrencyNote": true}),
            json!({"addedTypes": ["a"], "addedLines": ["1"], "removedTypes": ["a"], "isInitial": true, "showConcurrencyNote": true}),
            json!({"addedTypes": [1], "addedLines": ["1"], "removedTypes": [], "isInitial": true, "showConcurrencyNote": true}),
            json!({"addedTypes": [], "addedLines": [], "removedTypes": [], "isInitial": "yes", "showConcurrencyNote": true}),
        ];
        for value in bad {
            assert_eq!(parse_agent_listing_delta(&value), None, "{value}");
        }
    }
}
