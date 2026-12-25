//! Port of `packages/services/src/session/claude-native/importedClaudeTaskFileFilter.ts`
//! (56 lines): takes named fields out of an imported task file.
//!
//! A path names keys with a dot between them; a key that ends in `[]` names a list and goes on in
//! each of its members. An empty key ends a path without an effect. The keys that stay keep their
//! order.
//!
//! The file has no type of its own. A task file holds a conversation: nothing here writes it into
//! a text, and a failing test names the number of its row alone.
//!
//! Proven by the 1 `filter-paths` and 32 `filter` rows of lanes/t26/group_j_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

use serde_json::Value;

/// What an import leaves out: the mode, the model and the provider of the other program.
pub const DEFAULT_IMPORTED_CLAUDE_TASK_FILTER_PATHS: [&str; 4] = [
    "meta.mode",
    "meta.model",
    "meta.provider",
    "messages[].model",
];

/// A copy of `input` without the fields that `filter_paths` name.
pub fn filter_imported_claude_task_file_paths(input: &Value, filter_paths: &[&str]) -> Value {
    let mut cloned = input.clone();
    for path in filter_paths {
        let segments: Vec<&str> = path.split('.').collect();
        delete_path(&mut cloned, &segments);
    }
    cloned
}

const ARRAY_WILDCARD_SUFFIX: &str = "[]";

fn delete_path(value: &mut Value, segments: &[&str]) {
    let Some((segment, rest)) = segments.split_first() else {
        return;
    };
    let Some(object) = value.as_object_mut() else {
        return;
    };
    if segment.is_empty() {
        return;
    }
    if let Some(key) = segment.strip_suffix(ARRAY_WILDCARD_SUFFIX) {
        if let Some(Value::Array(items)) = object.get_mut(key) {
            for item in items {
                delete_path(item, rest);
            }
        }
    } else if rest.is_empty() {
        // A plain `remove` would put the last key into the gap.
        object.shift_remove(*segment);
    } else if let Some(next) = object.get_mut(*segment) {
        delete_path(next, rest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_j_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    #[test]
    fn named_fields_leave_and_the_rest_keeps_its_order() {
        let defaults = rows("filter-paths");
        assert_eq!(defaults.len(), 1);
        let paths = Value::from(DEFAULT_IMPORTED_CLAUDE_TASK_FILTER_PATHS.to_vec());
        assert_eq!(defaults[0]["paths"], paths);

        let rows = rows("filter");
        assert_eq!(rows.len(), 32);
        for (at, row) in rows.iter().enumerate() {
            let paths: Vec<&str> = row["paths"]
                .as_array()
                .expect("the paths")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let answer = filter_imported_claude_task_file_paths(&row["input"], &paths);
            assert!(row["text"] == answer.to_string().as_str(), "row {at}");
        }
    }
}
