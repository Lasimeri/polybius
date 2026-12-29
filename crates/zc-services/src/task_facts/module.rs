//! Port of `packages/services/src/task-facts/module.ts` (10 lines).
//!
//! The manifest of the module task-facts, a managed module of the original's
//! architecture-governance, in the layer app. Whoever changes `requires` there changes
//! architecture-policy.yaml with it, and a checker of the original compares the two.
//!
//! Proven by its `module` row of lanes/t26/module_manifests_two_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use crate::bot_project_runtime::module::ModuleManifest;

/// The manifest of the module task-facts.
pub const TASK_FACTS_MODULE: ModuleManifest = ModuleManifest {
    id: "task-facts",
    requires: &["shared"],
    provides: &["task-facts"],
    public_entrypoints: &["index.ts", "contract.ts", "repairSubagentTaskIndex.ts"],
};

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/module_manifests_two_probe.out");

    #[test]
    fn the_manifest_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "task-facts/module.ts")
            .expect("the file has a row");
        assert_eq!(
            serde_json::to_string(&TASK_FACTS_MODULE).expect("a manifest is JSON"),
            row["value"].to_string()
        );
    }
}
