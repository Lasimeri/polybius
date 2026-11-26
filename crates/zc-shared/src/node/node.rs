//! Port of `packages/shared/src/node.ts`: the node-only shared utilities (the `@zcode/shared/node`
//! subpath). This subpath must not be imported by renderer / browser bundles.

pub use super::atomic_file_lock::acquire_file_lock;
pub use super::gen_ui_paths::{
    GEN_UI_OUTPUT_DIRECTORY, GEN_UI_OUTPUT_ROOT_ENV, get_gen_ui_output_directory,
};
pub use super::network_capture::{create_node_network_capture, without_network_capture};
pub use super::official_plugin_cache::scan_official_plugin_cache_roots;
pub use super::private_file_persistence::{
    SharedFileLockOptions, atomic_write_private_text_file, backup_corrupt_file, with_file_lock,
};
pub use super::subagent_markdown_migration::{
    migrate_subagent_state_file, migrate_user_subagent_markdown,
};
