//! Port of `packages/services/src/bot-project-runtime/module.ts` (10 lines).
//!
//! The manifest of the module bot-project-runtime, a managed module of the original's
//! architecture-governance, in the layer app. Whoever changes `requires` there changes
//! architecture-policy.yaml with it, and a checker of the original compares the two.
//!
//! The original writes each manifest as a bare object `as const`. Its shape is [`ModuleManifest`],
//! which lives in this file because this is the first of the module.ts files to be ported; the
//! others take the type from here.
//!
//! Proven by the `module` row of lanes/t26/storage_startup_gate_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use serde::Serialize;

/// What a module of the services states about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleManifest {
    /// The module's name.
    pub id: &'static str,
    /// The modules it uses.
    pub requires: &'static [&'static str],
    /// The names it offers.
    pub provides: &'static [&'static str],
    /// The files through which other modules may enter it.
    pub public_entrypoints: &'static [&'static str],
}

/// The manifest of the module bot-project-runtime.
pub const BOT_PROJECT_RUNTIME_MODULE: ModuleManifest = ModuleManifest {
    id: "bot-project-runtime",
    requires: &["services", "shared", "remote-projects"],
    provides: &["bot-project-runtime"],
    public_entrypoints: &["index.ts", "contract.ts"],
};

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/storage_startup_gate_probe.out");

    #[test]
    fn the_manifest_of_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == "module")
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            serde_json::to_string(&BOT_PROJECT_RUNTIME_MODULE).expect("a manifest is JSON"),
            rows[0]["value"].to_string()
        );
    }
}
