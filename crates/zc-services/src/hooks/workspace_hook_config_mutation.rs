//! Port of `packages/services/src/hooks/workspaceHookConfigMutation.ts` (6 lines).
//!
//! The services' name for the change of a workspace's hook settings: three values and a type that
//! packages/shared holds, handed on unchanged.
//!
//! Proven by the `reexport` row of lanes/t26/module_manifests_probe.out, where each of the three
//! values is the very object of packages/shared (node 26.15.0; 24.14.0, which the original pins, is
//! not measured). A type leaves no row: that the fourth name is handed on is shown by the test.

pub use zc_shared::workspace_hook_mutation::{
    AtomicWorkspaceHookConfigWriteOptions, WorkspaceHookMutationError,
    atomic_write_workspace_hook_config, write_workspace_hook_configured_toggle,
};

#[cfg(test)]
mod tests {
    use std::any::{type_name, type_name_of_val};

    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/module_manifests_probe.out");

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
                { "name": "WorkspaceHookMutationError", "type": "function", "same": true },
                { "name": "atomicWriteWorkspaceHookConfig", "type": "function", "same": true },
                { "name": "writeWorkspaceHookConfiguredToggle", "type": "function", "same": true },
            ])
        );
        let here = [
            type_name::<WorkspaceHookMutationError>(),
            type_name_of_val(&atomic_write_workspace_hook_config),
            type_name_of_val(&write_workspace_hook_configured_toggle),
            type_name::<AtomicWorkspaceHookConfigWriteOptions>(),
        ];
        let foreign: Vec<&str> = here
            .into_iter()
            .filter(|name| !name.starts_with("zc_shared::workspace_hook_mutation::"))
            .collect();
        assert!(foreign.is_empty(), "not of zc-shared: {foreign:#?}");
    }
}
