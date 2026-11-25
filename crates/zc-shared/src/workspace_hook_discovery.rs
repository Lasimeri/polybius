//! Port of `packages/shared/src/workspace-hook-discovery.ts`: the discovery entry of workspace
//! hooks.
//!
//! The discovery barrel used to expose the monotonicity and mutation APIs as well, a second
//! exposure path: consumers could bypass the dedicated subpaths, and a broken re-export once kept
//! the desktop build from starting. The single-source rule demands "one API, exactly one exposure
//! path": this file exports only the config / digest discovery needs; mutation and monotonicity
//! must be consumed directly from their own package subpaths.

pub use crate::workspace_hook_config::*;
pub use crate::workspace_hook_digest::*;
