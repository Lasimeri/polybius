//! Port of `packages/shared/src/pluginStoreOrder.ts`: the display order of the plugin store.
//!
//! Differences from the TypeScript:
//! - `.catch(undefined)` is `.catch_(null)`: a `zc_schema` catch value is always a JSON value.
//!   The parsed object then holds `null` where zod holds `undefined`; both deserialize to `None`,
//!   so [`parse_plugin_store_order`] returns the same typed value.
//! - `pluginOrder` is a `BTreeMap`: it is a lookup from category to plugin order, and its key
//!   order is not shown anywhere.

use std::collections::BTreeMap;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, array, object, record, string};

fn order_list() -> Schema {
    array(string().trim().min(1)).transform(|items| {
        let mut seen = HashSet::new();
        let unique = items
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter(|item| seen.insert(item.as_str().unwrap_or_default().to_owned()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        Value::Array(unique)
    })
}

fn mode_order_schema() -> Schema {
    object([
        ("categoryOrder", order_list().optional()),
        ("pluginOrder", record(string(), order_list()).optional()),
    ])
}

fn plugin_store_order_schema() -> Schema {
    object([
        ("code", mode_order_schema().optional().catch_(Value::Null)),
        ("work", mode_order_schema().optional().catch_(Value::Null)),
    ])
}

/// The order of one store mode: categories, and plugins per category (type of
/// `modeOrderSchema`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginStoreModeOrder {
    /// Category ids, trimmed and without repeats (first occurrence wins).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_order: Option<Vec<String>>,
    /// Plugin ids per category, trimmed and without repeats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_order: Option<BTreeMap<String, Vec<String>>>,
}

/// The order of both store modes (type of `pluginStoreOrderSchema`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginStoreOrder {
    /// The code mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<PluginStoreModeOrder>,
    /// The work mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<PluginStoreModeOrder>,
}

/// The order is display configuration only: an invalid mode falls back on its own and must
/// neither block browsing the catalogue nor spoil the other mode.
pub fn parse_plugin_store_order(value: &Value) -> Option<PluginStoreOrder> {
    let parsed = plugin_store_order_schema().safe_parse(value).data?;
    zc_schema::typed::from_value(parsed).ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn to_json(order: &PluginStoreOrder) -> String {
        zc_json::stringify::to_string(&serde_json::to_value(order).expect("serializes"))
    }

    // From test/pluginStoreOrder.test.ts.
    #[test]
    fn normalises_both_levels_first_occurrence_wins_and_modes_do_not_inherit() {
        let order = parse_plugin_store_order(&json!({
            "code": {
                "categoryOrder": [" other ", "productivity", "other"],
                "pluginOrder": {"productivity": [" b@official ", "a@official", "b@official"]}
            }
        }))
        .expect("valid order");
        assert_eq!(
            to_json(&order),
            r#"{"code":{"categoryOrder":["other","productivity"],"pluginOrder":{"productivity":["b@official","a@official"]}}}"#
        );
    }

    #[test]
    fn missing_or_invalid_configuration_falls_back() {
        let cases = [Value::Null, json!(false), json!("bad"), json!([])];
        for value in cases {
            assert_eq!(parse_plugin_store_order(&value), None, "{value}");
        }
    }

    #[test]
    fn an_invalid_mode_is_isolated() {
        let order = parse_plugin_store_order(&json!({
            "code": {"categoryOrder": [3]},
            "work": {"categoryOrder": []}
        }))
        .expect("the object itself is valid");
        assert_eq!(to_json(&order), r#"{"work":{"categoryOrder":[]}}"#);
        let order = parse_plugin_store_order(&json!({
            "code": {"pluginOrder": {"productivity": [""]}}
        }))
        .expect("the object itself is valid");
        assert_eq!(order, PluginStoreOrder::default());
    }

    #[test]
    fn round_trips_a_normalised_order() {
        let value = json!({
            "code": {"categoryOrder": ["a"], "pluginOrder": {"a": ["p"], "b": ["q"]}},
            "work": {"pluginOrder": {}}
        });
        let order = parse_plugin_store_order(&value).expect("valid");
        assert_eq!(
            to_json(&order),
            r#"{"code":{"categoryOrder":["a"],"pluginOrder":{"a":["p"],"b":["q"]}},"work":{"pluginOrder":{}}}"#
        );
    }
}
