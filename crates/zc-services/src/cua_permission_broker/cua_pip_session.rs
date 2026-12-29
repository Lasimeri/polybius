//! Port of `packages/services/src/cua-permission-broker/cuaPipSession.ts` (17 lines): the service
//! that tells the picture-in-picture session of Computer Use what a session does.
//!
//! The trait has the original's name, `CuaPipSessionService`; its descriptor is called
//! `ICuaPipSessionService` there. The two types that the original cuts out of its union in place
//! are [`PipSessionFocusEvent`] and [`PipSessionLifecycleEvent`] of `zc_cua::pip_session`.
//!
//! CANCEL TOKENS. The original has no signal here. The two publish methods take a token, for they
//! hand an event to another process (judged, the service is not read); `dispose` takes none.
//!
//! The file has no type of its own.
//!
//! Proven by the `descriptor` row of lanes/t26/cua_ports_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured). The trait is a type only, proven by the files that use it.

use zc_cua::pip_session::{PipSessionFocusEvent, PipSessionLifecycleEvent};
use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait CuaPipSessionService: Send + Sync {
    fn publish_focus(
        &self,
        event: &PipSessionFocusEvent,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn publish_lifecycle(
        &self,
        event: &PipSessionLifecycleEvent,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn dispose(&self);
}

pub const I_CUA_PIP_SESSION_SERVICE: ServiceDescriptor<dyn CuaPipSessionService> =
    create_service_descriptor(ServiceChannels::CuaPipSession.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_CUA_PIP_SESSION_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/cua_ports_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "cua-permission-broker/cuaPipSession.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_CUA_PIP_SESSION_SERVICE.channel_name
        );
    }
}
