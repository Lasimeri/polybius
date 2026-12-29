//! Port of `packages/services/src/project-storage/module.ts` (10 lines).
//!
//! The manifest of the module project-storage, a managed module of the original's
//! architecture-governance, in the layer adapters. Whoever changes `requires` there changes
//! architecture-policy.yaml with it, and a checker of the original compares the two.
//!
//! Proven by its `module` row of lanes/t26/module_manifests_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use crate::bot_project_runtime::module::ModuleManifest;

/// The manifest of the module project-storage.
pub const PROJECT_STORAGE_MODULE: ModuleManifest = ModuleManifest {
    id: "project-storage",
    requires: &["shared", "sqlite-migrations", "services", "session"],
    provides: &["project-storage"],
    public_entrypoints: &["index.ts", "contract.ts", "startup.ts", "startup-entry.ts"],
};

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/module_manifests_probe.out");

    #[test]
    fn the_manifest_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "project-storage/module.ts")
            .expect("the file has a row");
        assert_eq!(
            serde_json::to_string(&PROJECT_STORAGE_MODULE).expect("a manifest is JSON"),
            row["value"].to_string()
        );
    }
}
