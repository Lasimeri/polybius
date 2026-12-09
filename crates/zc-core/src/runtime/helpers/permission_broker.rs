//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/permission-broker.ts`: whether a
//! permission broker also resolves requests and lists pending requests.
//!
//! Uses lane t8's `PermissionBrokerOptionalMethod` and `PermissionBrokerPort::implements`
//! (`zc-contracts/src/interfaces/permission_port.rs`, request R-T6-1).
//!
//! The original's type guards (`broker is ResolvablePermissionBroker`) are booleans; the
//! `ResolvablePermissionBroker` and `InspectablePermissionBroker` interfaces are the port's
//! optional methods `resolve_permission` and `list_pending_requests`.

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

#[cfg(test)]
mod tests {
    use zc_contracts::interfaces::permission_port::{
        PermissionBrokerRequest, PermissionBrokerRequestOptions, PermissionBrokerResult,
    };
    use zc_contracts::interfaces::session_port::PortError;

    use super::*;

    struct RequestOnly;

    impl PermissionBrokerPort for RequestOnly {
        fn request_permission(
            &self,
            _request: &PermissionBrokerRequest,
            _options: &PermissionBrokerRequestOptions,
        ) -> Result<PermissionBrokerResult, PortError> {
            Err(PortError::failed("unused"))
        }
    }

    struct Full;

    impl PermissionBrokerPort for Full {
        fn implements(&self, _method: PermissionBrokerOptionalMethod) -> bool {
            true
        }

        fn request_permission(
            &self,
            _request: &PermissionBrokerRequest,
            _options: &PermissionBrokerRequestOptions,
        ) -> Result<PermissionBrokerResult, PortError> {
            Err(PortError::failed("unused"))
        }
    }

    /// Probe `lanes/t6/run3_probe.ts` (rows `broker`).
    #[test]
    fn detects_the_optional_methods() {
        assert!(!is_resolvable_permission_broker(&RequestOnly));
        assert!(!is_inspectable_permission_broker(&RequestOnly));
        assert!(is_resolvable_permission_broker(&Full));
        assert!(is_inspectable_permission_broker(&Full));
    }
}
