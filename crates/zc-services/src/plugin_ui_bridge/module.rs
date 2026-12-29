//! Port of `packages/services/src/plugin-ui-bridge/module.ts` (11 lines).
//!
//! The manifest of the module plugin-ui-bridge, a managed module of the original's
//! architecture-governance. The module is a service of the host: it reads and checks the `ui://`
//! resources of plugins, registers the sandbox with the main process, passes on the tool calls that
//! an interface starts, and holds the way by which tools of an app are registered, claimed and
//! answered (appToolsContract.ts).
//!
//! Proven by its `module` row of lanes/t26/module_manifests_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use crate::bot_project_runtime::module::ModuleManifest;

/// The manifest of the module plugin-ui-bridge.
pub const PLUGIN_UI_BRIDGE_MODULE: ModuleManifest = ModuleManifest {
    id: "plugin-ui-bridge",
    requires: &["services", "shared", "mcp-apps-protocol"],
    provides: &["plugin-ui-bridge-service"],
    public_entrypoints: &[
        "index.ts",
        "contract.ts",
        "appToolsContract.ts",
        "samplingContract.ts",
    ],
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
            .find(|row| row["file"] == "plugin-ui-bridge/module.ts")
            .expect("the file has a row");
        assert_eq!(
            serde_json::to_string(&PLUGIN_UI_BRIDGE_MODULE).expect("a manifest is JSON"),
            row["value"].to_string()
        );
    }
}
