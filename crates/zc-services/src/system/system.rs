//! Port of `packages/services/src/system/system.ts` (16 lines): the contract of the service that
//! tells what computer the program runs on.
//!
//! WHAT STANDS BEHIND IT. `probe_intranet` asks whether a network can be reached. The targets come
//! from the caller; this file names no host and opens nothing. The service behind it opens
//! connections to those targets and is judged by its own file.
//!
//! The file has no type of its own.
//!
//! CANCEL TOKENS. The original has no signal here. `probe_intranet` takes a token, for it waits on
//! other machines. `info` and `list_integrated_terminal_shells` take none: they read this computer
//! (judged, the service is not read).
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_six_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The trait is a type only, proven by the files that
//! use it.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::intranet_probe::{IntranetProbeRequest, IntranetProbeResult};
use zc_shared::protocol::{IntegratedTerminalShellOption, SystemInfo};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait ISystemService: Send + Sync {
    fn info(&self) -> Result<SystemInfo, SharedError>;

    fn list_integrated_terminal_shells(
        &self,
    ) -> Result<Vec<IntegratedTerminalShellOption>, SharedError>;

    fn probe_intranet(
        &self,
        request: &IntranetProbeRequest,
        cancel: &CancelToken,
    ) -> Result<IntranetProbeResult, SharedError>;
}

pub const I_SYSTEM_SERVICE: ServiceDescriptor<dyn ISystemService> =
    create_service_descriptor(ServiceChannels::System.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_SYSTEM_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_six_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "system/system.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_SYSTEM_SERVICE.channel_name
        );
    }
}
