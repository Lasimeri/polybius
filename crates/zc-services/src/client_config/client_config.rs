//! Port of `packages/services/src/client-config/clientConfig.ts` (15 lines): reads the public
//! configuration for a window. A module takes its own fields from the answer and keeps no second
//! cache of the request.
//!
//! BEHIND THE CONTRACT stands clientConfigService.ts (read), which ends in a request to the
//! vendor's own endpoint: it is not ported and waits for the owner.
//!
//! CANCEL TOKENS. The original has no signal here. `get_snapshot` takes a token, for it waits on
//! another machine.
//!
//! The file has no type of its own.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_two_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The trait is a type only, proven by the files that
//! use it.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::client_config::{ClientConfigReadOptions, ClientConfigSnapshot};
use zc_shared::errors::SharedError;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait IClientConfigService: Send + Sync {
    /// The public configuration. No options and empty options ask for the same.
    fn get_snapshot(
        &self,
        options: Option<&ClientConfigReadOptions>,
        cancel: &CancelToken,
    ) -> Result<ClientConfigSnapshot, SharedError>;
}

pub const I_CLIENT_CONFIG_SERVICE: ServiceDescriptor<dyn IClientConfigService> =
    create_service_descriptor(ServiceChannels::ClientConfig.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_CLIENT_CONFIG_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_two_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "client-config/clientConfig.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_CLIENT_CONFIG_SERVICE.channel_name
        );
    }
}
