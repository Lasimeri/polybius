//! Lane o2 test harness: compiles lane o2 files with rustc directly while files of other lanes
//! that they import are still one-line stubs (an unresolved import stops the whole crate before
//! type checking). Stand-ins live in stub_*.rs beside this file. Not part of the workspace.
//! (Supersedes lanes/o2/harness/lib.rs, which is kept only because files cannot be deleted.)
#![allow(dead_code)]

#[path = "/path/to/polybius-dev/Rust-Port/lanes/o2/harness/stub_foreign.rs"]
mod stub_foreign;
pub use stub_foreign::{
    app_runtime_preferences, background_task_controls, browser_use, channel_mention,
    command_types, conversation_selection, conversation_share_tool_presentation,
    dynamic_workflow_feature, execution_output_preview, highspeed, mcp_apps, model_provider_family,
    model_selection, provider_family_connection_selection, remote_asset_install_mode,
    remote_resource_packages, source_server, workspace_purpose, zcode_protocol,
    zcode_protocol_legacy_types,
};

#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/conversation_share_content.rs"]
pub mod conversation_share_content;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_task_types_core.rs"]
pub mod zcode_task_types_core;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_agent_policy.rs"]
pub mod zcode_agent_policy;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/protocol.rs"]
pub mod protocol;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/remote_app_config.rs"]
pub mod remote_app_config;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/remote_ssh_host_key.rs"]
pub mod remote_ssh_host_key;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/subagents_types.rs"]
pub mod subagents_types;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/subagent_profile.rs"]
pub mod subagent_profile;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/coding_plan_subscription.rs"]
pub mod coding_plan_subscription;
/// Lane o1's real file (its imports are harness stand-ins).
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/remote_target.rs"]
pub mod remote_target;

pub mod bots {
    #[allow(clippy::module_inception)]
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/bots/bots.rs"]
    pub mod bots;
    pub use bots::*;
}

pub mod zcode_protocol_v4 {
    pub use crate::stub_foreign::v4::{
        attachment_ref, core, create_workflow_display, session_config, shared_context_import,
        shared_context_ref, submission, tool_display, workflow_row_meta, workspace_hook_review,
    };

    #[path = "/path/to/polybius-dev/Rust-Port/lanes/o2/harness/stub_workflow_artifacts.rs"]
    pub mod workflow_artifacts;
    #[path = "/path/to/polybius-dev/Rust-Port/lanes/o2/harness/stub_workflow_runs_unlisted.rs"]
    pub mod workflow_runs_unlisted;

    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/workflow_runs.rs"]
    pub mod workflow_runs;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/workflow_runs_caps.rs"]
    pub mod workflow_runs_caps;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/workflow_runs_holes.rs"]
    pub mod workflow_runs_holes;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/workflow_runs_eviction.rs"]
    pub mod workflow_runs_eviction;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/input_intent.rs"]
    pub mod input_intent;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/rows.rs"]
    pub mod rows;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/snapshot.rs"]
    pub mod snapshot;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/delta.rs"]
    pub mod delta;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/sessions_index_workflow_activity.rs"]
    pub mod sessions_index_workflow_activity;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs"]
    pub mod sessions_index;
    #[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_protocol_v4/workflow_runs_delta.rs"]
    pub mod workflow_runs_delta;
}
