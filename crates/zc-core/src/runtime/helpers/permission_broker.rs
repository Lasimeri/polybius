//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/permission-broker.ts`: whether a
//! permission broker also resolves requests and lists pending requests.
//!
//! WAITS ON (lane t8, its part 4): `PermissionBrokerOptionalMethod` and
//! `PermissionBrokerPort::implements` in `zc-contracts/src/interfaces/permission_port.rs`
//! (request R-T6-1). Written against the requested shape, wrapped until it exists.
//!
//! The original's type guards (`broker is ResolvablePermissionBroker`) are booleans; the
//! `ResolvablePermissionBroker` and `InspectablePermissionBroker` interfaces are the port's
//! optional methods `resolve_permission` and `list_pending_requests`.

#[cfg(any())]
mod unverified {
    use zc_contracts::interfaces::permission_port::{
        PermissionBrokerOptionalMethod, PermissionBrokerPort,
    };

    /// `isResolvablePermissionBroker`.
    pub fn is_resolvable_permission_broker(broker: &dyn PermissionBrokerPort) -> bool {
        broker.implements(PermissionBrokerOptionalMethod::ResolvePermission)
    }

    /// `isInspectablePermissionBroker`.
    pub fn is_inspectable_permission_broker(broker: &dyn PermissionBrokerPort) -> bool {
        broker.implements(PermissionBrokerOptionalMethod::ListPendingRequests)
    }
} // mod unverified
