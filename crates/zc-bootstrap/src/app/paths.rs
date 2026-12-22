//! Port of `apps/zcode-cli/packages/bootstrap/src/app/paths.ts` (37 lines): the storage paths of
//! the CLI.

use zc_contracts::interfaces::shared::{ProjectId, create_project_id};
use zc_core::memory::project_root::{ProjectMemoryRootInput, resolve_project_memory_root};
use zc_core::runtime::deps::{basename, join};

/// `getCliStorageRoot`.
pub fn get_cli_storage_root(storage_root: &str) -> String {
    if basename(storage_root) == "cli" {
        storage_root.to_string()
    } else {
        join(&[storage_root, "cli"])
    }
}

/// `getPluginStorageRoot`.
pub fn get_plugin_storage_root(cli_storage_root: &str) -> String {
    join(&[cli_storage_root, "plugins"])
}

/// `getModelIoDir`.
pub fn get_model_io_dir(cli_storage_root: &str, is_development: bool) -> String {
    join(&[
        cli_storage_root,
        if is_development { "debug" } else { "rollout" },
    ])
}

/// `getProjectMemoryRoot`.
pub fn get_project_memory_root(
    cli_storage_root: &str,
    working_directory: &str,
    workspace_identity: Option<&str>,
) -> String {
    resolve_project_memory_root(&ProjectMemoryRootInput {
        cli_storage_root: cli_storage_root.to_string(),
        workspace_identity: workspace_identity.map(str::to_string),
        workspace_path: working_directory.to_string(),
    })
}

/// `projectIdFromDirectory`: lower case, runs outside `[a-z0-9._-]` become `-`, edge dashes are
/// trimmed, at most 80 UTF-16 units, `default` when empty.
pub fn project_id_from_directory(directory: &str) -> ProjectId {
    let lowered = directory.to_lowercase();
    let mut replaced = String::with_capacity(lowered.len());
    let mut in_run = false;
    for c in lowered.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-') {
            replaced.push(c);
            in_run = false;
        } else if !in_run {
            replaced.push('-');
            in_run = true;
        }
    }
    let trimmed = replaced.trim_matches('-');
    let sliced: String = trimmed.chars().take(80).collect();
    create_project_id(Some(if sliced.is_empty() {
        "default"
    } else {
        &sliced
    }))
}
