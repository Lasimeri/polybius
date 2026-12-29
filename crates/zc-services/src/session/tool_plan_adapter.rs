//! Port of `packages/services/src/session/toolPlanAdapter.ts` (5 lines).
//!
//! The services' name for the reading of a plan out of a tool's input and output: three functions
//! that packages/shared holds, handed on unchanged.
//!
//! Proven by the `reexport` row of lanes/t26/module_manifests_two_probe.out, where each of the three
//! is the very object of packages/shared (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

pub use zc_shared::tool_plan_adapter::{
    extract_plan_steps_from_tool_input, extract_plan_steps_from_tool_output, is_todo_plan_tool_name,
};

#[cfg(test)]
mod tests {
    use std::any::type_name_of_val;

    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/module_manifests_two_probe.out");

    #[test]
    fn the_names_are_those_of_the_shared_crate() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["kind"] == "reexport")
            .expect("the file has a row");
        assert_eq!(
            row["names"],
            json!([
                { "name": "extractPlanStepsFromToolInput", "type": "function", "same": true },
                { "name": "extractPlanStepsFromToolOutput", "type": "function", "same": true },
                { "name": "isTodoPlanToolName", "type": "function", "same": true },
            ])
        );
        let here = [
            type_name_of_val(&extract_plan_steps_from_tool_input),
            type_name_of_val(&extract_plan_steps_from_tool_output),
            type_name_of_val(&is_todo_plan_tool_name),
        ];
        let foreign: Vec<&str> = here
            .into_iter()
            .filter(|name| !name.starts_with("zc_shared::tool_plan_adapter::"))
            .collect();
        assert!(foreign.is_empty(), "not of zc-shared: {foreign:#?}");
    }
}
