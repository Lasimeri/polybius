//! Lane s05 harness for zc-shared: compiles the lane s05 files with rustc directly while files
//! of other lanes that the whole crate imports are still one-line stubs. Stand-ins for the
//! foreign items these files import are in this file. Not part of the workspace.
#![allow(dead_code)]

/// Stand-in for the items of lane o2's `zcode_task_types_core.rs` that lane s05 files import.
pub mod zcode_task_types_core {
    use serde::{Deserialize, Serialize};

    /// `ZCodeProvider`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub enum ZCodeProvider {
        /// `glm`.
        #[default]
        #[serde(rename = "glm")]
        Glm,
    }

    /// `ZCodeTaskMode`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum ZCodeTaskMode {
        /// `default`.
        Default,
        /// `yolo`.
        Yolo,
        /// `guarded`.
        Guarded,
        /// `plan`.
        Plan,
        /// `edit`.
        Edit,
        /// `acceptEdits`.
        AcceptEdits,
        /// `auto`.
        Auto,
        /// `dontAsk`.
        DontAsk,
        /// `bypassPermissions`.
        BypassPermissions,
        /// `autoEdit`.
        AutoEdit,
        /// `build`.
        Build,
    }
}

#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/endpoint_hostname.rs"]
pub mod endpoint_hostname;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/zcode_media_policy.rs"]
pub mod zcode_media_policy;
