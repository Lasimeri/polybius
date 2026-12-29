//! Port of `packages/services/src/gen-ui/module.ts` (6 lines).
//!
//! The manifest of the module gen-ui-service.
//!
//! Proven by its `module` row of lanes/t26/module_manifests_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use crate::bot_project_runtime::module::ModuleManifest;

/// The manifest of the module gen-ui-service.
pub const GEN_UI_SERVICE_MODULE: ModuleManifest = ModuleManifest {
    id: "gen-ui-service",
    requires: &[
        "services",
        "shared",
        "rpc",
        "gen-ui-protocol",
        "mcp-apps-protocol",
    ],
    provides: &["gen-ui-service"],
    public_entrypoints: &["index.ts", "contract.ts", "node.ts"],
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
            .find(|row| row["file"] == "gen-ui/module.ts")
            .expect("the file has a row");
        assert_eq!(
            serde_json::to_string(&GEN_UI_SERVICE_MODULE).expect("a manifest is JSON"),
            row["value"].to_string()
        );
    }
}
