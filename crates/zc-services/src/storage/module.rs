//! Port of `packages/services/src/storage/module.ts` (10 lines).
//!
//! The manifest of the module storage: the scan of what the program's data takes on the disk, and
//! its cleaning, for the page "storage" of the settings. What it requires is kept equal to the
//! original's architecture-policy.yaml; only contract.ts is open to other modules.
//!
//! Proven by its `module` row of lanes/t26/module_manifests_two_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use crate::bot_project_runtime::module::ModuleManifest;

/// The manifest of the module storage.
pub const STORAGE_MODULE: ModuleManifest = ModuleManifest {
    id: "storage",
    requires: &["shared", "rpc", "services"],
    provides: &["storage-service"],
    public_entrypoints: &["contract.ts"],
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
            .find(|row| row["file"] == "storage/module.ts")
            .expect("the file has a row");
        assert_eq!(
            serde_json::to_string(&STORAGE_MODULE).expect("a manifest is JSON"),
            row["value"].to_string()
        );
    }
}
