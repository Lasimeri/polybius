//! Port of `packages/services/src/cua-permission-broker/cuaPermissionService.ts` (55 lines): the
//! descriptor of the service for the permissions of Computer Use.
//!
//! The types, the trait and the two functions belong to `zc_cua`, as they belong to the original's
//! package beside this one; they are re-exported, so that the callers of the services take them
//! from here. The original's own `ICuaPermissionService` extends that interface by nothing, so the
//! trait is the same one. Its methods keep their error type, `zc_cua::broker::CallError`, and
//! their cancel tokens.
//!
//! The file has no type of its own.
//!
//! Proven by the `descriptor` row of lanes/t26/cua_ports_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

pub use zc_cua::broker::{
    CuaPermissionRestartOptions, CuaPermissionRestartResult, CuaPermissionState,
    CuaPermissionStatus, CuaPermissionStatusQueryOptions, CuaPermissionStatusResult,
    CuaPermissionStatusUnavailable, ICuaPermissionService,
};
/// Taken from the file of pure functions and never written again here: whether leaving the options
/// out captures the screen is a promise about privacy, and a copy could drift from it.
pub use zc_cua::broker_ports::{
    is_cua_permission_status_available, should_run_cua_screen_capture_probe,
};
use zc_shared::channels::ServiceChannels;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub const I_CUA_PERMISSION_SERVICE: ServiceDescriptor<dyn ICuaPermissionService> =
    create_service_descriptor(ServiceChannels::CuaPermission.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_CUA_PERMISSION_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/cua_ports_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "cua-permission-broker/cuaPermissionService.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_CUA_PERMISSION_SERVICE.channel_name
        );
    }
}
