//! Port of `packages/provider/src/owned-order.ts`: the order of members that Built-in and
//! Personal own together.
//!
//! The TypeScript is generic over a string subtype; the Rust works on `String` ids.

use std::collections::HashSet;

/// Normalizes the sortable members that Built-in and Personal own together.
///
/// Unordered Built-in members must stay before the user's order and unordered Personal members
/// after it; otherwise, after the remote side adds a Built-in member, the next Personal write
/// would wrongly move it to the end of the whole list.
pub fn resolve_owned_order<S: AsRef<str>>(
    builtin_ids: &[S],
    personal_ids: &[S],
    requested_order: &[S],
) -> Vec<String> {
    let builtin = unique_in_order(builtin_ids);
    let builtin_set: HashSet<&str> = builtin.iter().map(String::as_str).collect();
    let personal: Vec<String> = unique_in_order(personal_ids)
        .into_iter()
        .filter(|id| !builtin_set.contains(id.as_str()))
        .collect();
    let members: HashSet<&str> = builtin
        .iter()
        .chain(personal.iter())
        .map(String::as_str)
        .collect();
    let ordered: Vec<String> = unique_in_order(requested_order)
        .into_iter()
        .filter(|id| members.contains(id.as_str()))
        .collect();
    let ordered_set: HashSet<&str> = ordered.iter().map(String::as_str).collect();
    let mut result: Vec<String> = builtin
        .iter()
        .filter(|id| !ordered_set.contains(id.as_str()))
        .cloned()
        .collect();
    result.extend(ordered.iter().cloned());
    result.extend(
        personal
            .iter()
            .filter(|id| !ordered_set.contains(id.as_str()))
            .cloned(),
    );
    result
}

fn unique_in_order<S: AsRef<str>>(values: &[S]) -> Vec<String> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut result: Vec<String> = Vec::new();
    for value in values {
        let value = value.as_ref();
        if !seen.insert(value) {
            continue;
        }
        result.push(value.to_string());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unordered_builtin_stays_first_and_unordered_personal_last() {
        let order = resolve_owned_order(&["b1", "b2", "b3"], &["p1", "p2"], &["p2", "b2"]);
        assert_eq!(order, ["b1", "b3", "p2", "b2", "p1"]);
    }

    #[test]
    fn duplicates_and_unknown_ids_are_dropped() {
        let order = resolve_owned_order(
            &["b1", "b1", "shared"],
            &["shared", "p1", "p1"],
            &["ghost", "p1", "p1", "b1"],
        );
        assert_eq!(order, ["shared", "p1", "b1"]);
    }

    #[test]
    fn empty_inputs_give_an_empty_order() {
        let none: [&str; 0] = [];
        assert!(resolve_owned_order(&none, &none, &none).is_empty());
    }
}
