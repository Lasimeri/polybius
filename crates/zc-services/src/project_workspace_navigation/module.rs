//! Port of `packages/services/src/project-workspace-navigation/module.ts` (7 lines).
//!
//! The manifest of the module project-workspace-navigation: how the host of a window moves through
//! the directories of a project. What it requires has to agree with the original's
//! architecture-policy.
//!
//! Proven by its `module` row of lanes/t26/module_manifests_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use crate::bot_project_runtime::module::ModuleManifest;

/// The manifest of the module project-workspace-navigation.
pub const PROJECT_WORKSPACE_NAVIGATION_MODULE: ModuleManifest = ModuleManifest {
    id: "project-workspace-navigation",
    requires: &["project", "project-catalog", "remote-projects", "shared"],
    provides: &["project-workspace-navigation"],
    public_entrypoints: &["index.ts", "contract.ts"],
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
            .find(|row| row["file"] == "project-workspace-navigation/module.ts")
            .expect("the file has a row");
        assert_eq!(
            serde_json::to_string(&PROJECT_WORKSPACE_NAVIGATION_MODULE)
                .expect("a manifest is JSON"),
            row["value"].to_string()
        );
    }
}
