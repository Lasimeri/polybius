//! Port of `packages/services/src/project-catalog/selection-id.ts` (4 lines).
//!
//! Proven by the 8 `selection` rows of lanes/t26/group_b_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

/// The id of a project in a list to choose from. It keeps the projects of different hosts apart and
/// says nothing of a workspace's identity or path.
pub fn project_selection_id(host_id: &str, id: &str) -> String {
    format!(
        "[{},{}]",
        zc_json::stringify::quote(host_id),
        zc_json::stringify::quote(id)
    )
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_b_probe.out");

    #[test]
    fn an_id_is_that_of_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "selection" {
                continue;
            }
            count += 1;
            let text = |name: &str| row[name].as_str().expect("a text");
            assert_eq!(
                project_selection_id(text("hostId"), text("id")),
                text("answer")
            );
        }
        assert_eq!(count, 8);
    }
}
