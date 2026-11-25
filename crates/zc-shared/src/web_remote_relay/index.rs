//! Port of `packages/shared/src/web-remote-relay/index.ts`: the public entry of the relay
//! module.
//!
//! The new sources used to be scattered over the legacy root directory, where CI could not
//! establish their ownership; the public entry is concentrated in a managed module.

pub use super::adapters::heartbeat::WebRemoteControlV2Heartbeat;
pub use super::contract::*;
pub use super::domain::heartbeat_timing::*;
pub use super::domain::retry::*;
