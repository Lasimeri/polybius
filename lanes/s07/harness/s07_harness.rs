//! Lane s07 test harness: compiles the lane s07 files with rustc directly, while the crate as a
//! whole cannot be checked (an unresolved import of another lane's one-line stub stops rustc
//! before type checking). The real files they import are mounted by path at the root, so
//! `crate::x` and `super::x` resolve as inside zc-shared; the files that are still stubs are
//! replaced by the stand-ins of `stubs.rs`. Not part of the workspace.
#![allow(dead_code)]

// Paths are relative to this file: lanes/s07/harness/ -> the repository root is three levels up.
macro_rules! real {
    ($($name:ident = $file:literal),* $(,)?) => {
        $(
            #[path = $file]
            pub mod $name;
        )*
    };
}

// Files of other lanes, real.
real! {
    errors = "../../../crates/zc-shared/src/errors.rs",
    background_task_controls = "../../../crates/zc-shared/src/background_task_controls.rs",
    plugin_store_order = "../../../crates/zc-shared/src/plugin_store_order.rs",
    runtime_env = "../../../crates/zc-shared/src/runtime_env.rs",
    workspace_hook_config = "../../../crates/zc-shared/src/workspace_hook_config.rs",
    remote_target = "../../../crates/zc-shared/src/remote_target.rs",
    remote_asset_install_mode = "../../../crates/zc-shared/src/remote_asset_install_mode.rs",
    remote_resource_packages = "../../../crates/zc-shared/src/remote_resource_packages.rs",
    settings_source = "../../../crates/zc-shared/src/settings_source.rs",
    assistant_message_parts = "../../../crates/zc-shared/src/assistant_message_parts.rs",
    streaming_tool_input_preview = "../../../crates/zc-shared/src/streaming_tool_input_preview.rs",
    model_selection = "../../../crates/zc-shared/src/model_selection.rs",
    provider_family_connection_selection = "../../../crates/zc-shared/src/provider_family_connection_selection.rs",
    model_execution = "../../../crates/zc-shared/src/model_execution.rs",
    api_key_usage_scene = "../../../crates/zc-shared/src/api_key_usage_scene.rs",
    oauth = "../../../crates/zc-shared/src/oauth.rs",
    version = "../../../crates/zc-shared/src/version.rs",
    zcode_media_policy = "../../../crates/zc-shared/src/zcode_media_policy.rs",
    project_access_token = "../../../crates/zc-shared/src/project_access_token.rs",
}

pub mod zcode_protocol {
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol/trace.rs"]
    pub mod trace;
}

pub mod zcode_protocol_v4 {
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/core.rs"]
    pub mod core;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/wire_binary.rs"]
    pub mod wire_binary;
}

// Stand-ins for files that are still stubs.
mod stubs;
pub use stubs::{cloud_content, plugin_marketplaces, rewards_embedded, zcode_endpoint};

// Lane s07 files (mounted as they are finished).
real! {
    memory = "../../../crates/zc-shared/src/memory.rs",
    project_access_token_response = "../../../crates/zc-shared/src/project_access_token_response.rs",
    settings_errors = "../../../crates/zc-shared/src/settings_errors.rs",
    background_task_control_merge = "../../../crates/zc-shared/src/background_task_control_merge.rs",
    background_bash_jobs = "../../../crates/zc-shared/src/background_bash_jobs.rs",
    client_config = "../../../crates/zc-shared/src/client_config.rs",
    env = "../../../crates/zc-shared/src/env.rs",
}
