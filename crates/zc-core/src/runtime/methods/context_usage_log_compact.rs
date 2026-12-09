//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/context-usage-log-compact.ts` (107
//! lines): the compact log form of a context-usage snapshot (counts instead of lists, the top 5
//! contributors of each category).
//!
//! The snapshot is the original's `Record<string, unknown>`, so the port works on a JSON object.
//! A key whose value is `undefined` in the original is absent here (JSON serialisation drops it
//! there too).

use serde_json::{Map, Value};

/// `CONTEXT_USAGE_TOP_CONTRIBUTOR_LIMIT`.
const CONTEXT_USAGE_TOP_CONTRIBUTOR_LIMIT: usize = 5;

/// `compactContextUsageSnapshot(snapshot)`.
pub fn compact_context_usage_snapshot(snapshot: &Map<String, Value>) -> Map<String, Value> {
    let mut result = Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            result.insert(key.to_owned(), value);
        }
    };
    let field = |key: &str| snapshot.get(key).cloned();
    put("tokenMethod", field("tokenMethod"));
    put("confidence", field("confidence"));
    put("tokenizer", field("tokenizer"));
    put("totalChars", field("totalChars"));
    put("totalTokens", field("totalTokens"));
    put("model", field("model"));
    put("categories", field("categories"));
    put(
        "categoryBreakdown",
        compact_category_breakdown(snapshot.get("categoryBreakdown")).map(Value::Array),
    );
    put("messageBreakdown", field("messageBreakdown"));
    put("mcpToolCount", array_length(snapshot.get("mcpTools")));
    put("skillCount", array_length(snapshot.get("skills")));
    put(
        "systemPromptSectionCount",
        array_length(snapshot.get("systemPromptSections")),
    );
    put("systemToolCount", array_length(snapshot.get("systemTools")));
    put("warningCount", array_length(snapshot.get("warnings")));
    result
}

/// `compactCategoryBreakdown(value)`.
fn compact_category_breakdown(value: Option<&Value>) -> Option<Vec<Value>> {
    let Some(Value::Array(categories)) = value else {
        return None;
    };
    Some(
        categories
            .iter()
            .filter_map(Value::as_object)
            .map(|category| {
                let mut contributors: Vec<&Map<String, Value>> = match category.get("contributors")
                {
                    Some(Value::Array(list)) => list.iter().filter_map(Value::as_object).collect(),
                    _ => Vec::new(),
                };
                let mut compact = pick_defined(
                    category,
                    &[
                        "chars",
                        "confidence",
                        "name",
                        "percentTokens",
                        "source",
                        "tokenMethod",
                        "tokens",
                        "tokenizer",
                    ],
                );
                compact.insert(
                    "contributorCount".to_owned(),
                    Value::from(contributors.len()),
                );
                // `toSorted((l, r) => sortValue(r) - sortValue(l))`: a stable descending sort.
                contributors.sort_by(|left, right| {
                    contributor_sort_value(right)
                        .partial_cmp(&contributor_sort_value(left))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                compact.insert(
                    "contributors".to_owned(),
                    Value::Array(
                        contributors
                            .into_iter()
                            .take(CONTEXT_USAGE_TOP_CONTRIBUTOR_LIMIT)
                            .map(|contributor| {
                                Value::Object(compact_context_usage_contributor(contributor))
                            })
                            .collect(),
                    ),
                );
                Value::Object(compact)
            })
            .collect(),
    )
}

/// `compactContextUsageContributor(contributor)`.
fn compact_context_usage_contributor(contributor: &Map<String, Value>) -> Map<String, Value> {
    pick_defined(
        contributor,
        &[
            "cacheHint",
            "categorySource",
            "chars",
            "confidence",
            "count",
            "injectionTarget",
            "kind",
            "label",
            "name",
            "path",
            "readOnly",
            "role",
            "scope",
            "serverName",
            "sideEffectScope",
            "source",
            "tokenMethod",
            "tokens",
            "tokenizer",
        ],
    )
}

/// `pickDefined(source, keys)`: the keys in the given order, present ones only.
fn pick_defined(source: &Map<String, Value>, keys: &[&str]) -> Map<String, Value> {
    let mut result = Map::new();
    for key in keys {
        if let Some(value) = source.get(*key) {
            result.insert((*key).to_owned(), value.clone());
        }
    }
    result
}

/// `contributorSortValue(contributor)`: finite `tokens`, else finite `chars`, else finite
/// `count`, else 0 (a JSON number is always finite).
fn contributor_sort_value(contributor: &Map<String, Value>) -> f64 {
    ["tokens", "chars", "count"]
        .iter()
        .find_map(|key| contributor.get(*key).and_then(Value::as_f64))
        .unwrap_or(0.0)
}

/// `arrayLength(value)`.
fn array_length(value: Option<&Value>) -> Option<Value> {
    match value {
        Some(Value::Array(list)) => Some(Value::from(list.len())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_a_snapshot_as_the_original() {
        let snapshot = serde_json::json!({
            "tokenMethod": "estimate",
            "totalTokens": 120,
            "model": "m",
            "mcpTools": [1, 2],
            "skills": [],
            "warnings": "x",
            "extra": true,
            "categoryBreakdown": [
                7,
                {
                    "name": "tools",
                    "tokens": 50,
                    "other": 1,
                    "contributors": [
                        { "name": "a", "chars": 9 },
                        { "name": "b", "tokens": 30, "junk": 1 },
                        { "name": "c", "count": 40 },
                        "skip",
                        { "name": "d" },
                        { "name": "e", "tokens": 30 },
                        { "name": "f", "tokens": 1 },
                        { "name": "g", "tokens": 2 }
                    ]
                },
                { "name": "empty" }
            ]
        });
        let compact = compact_context_usage_snapshot(snapshot.as_object().unwrap());
        // Pinned by lanes/t10/context_usage_log_compact_probe.ts (the original's JSON.stringify).
        let expected = concat!(
            r#"{"tokenMethod":"estimate","totalTokens":120,"model":"m","categoryBreakdown":"#,
            r#"[{"name":"tools","tokens":50,"contributorCount":7,"contributors":"#,
            r#"[{"count":40,"name":"c"},{"name":"b","tokens":30},{"name":"e","tokens":30},"#,
            r#"{"chars":9,"name":"a"},{"name":"g","tokens":2}]},"#,
            r#"{"name":"empty","contributorCount":0,"contributors":[]}],"#,
            r#""mcpToolCount":2,"skillCount":0}"#
        );
        assert_eq!(
            serde_json::to_string(&Value::Object(compact)).unwrap(),
            expected
        );
    }
}
