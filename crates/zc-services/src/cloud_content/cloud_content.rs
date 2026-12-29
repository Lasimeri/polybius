//! Port of `packages/services/src/cloud-content/cloudContent.ts` (13 lines): fetches published
//! media and prepares a content bundle to be shown.
//!
//! BEHIND THE CONTRACT stands cloudContentService.ts (not read): it is not ported yet and is
//! judged at its own position of the queue.
//!
//! The parameters are taken one by one. Names of the port for what the original writes in place:
//! [`PublishedMediaKind`], [`PreparedCloudContent`]. `read_published_media` answers a bare text in
//! the original too.
//!
//! CANCEL TOKENS. The original has no signal here. `read_published_media` and `prepare` take a
//! token, for what they are asked for is published elsewhere; `release` takes none (read from the
//! contract alone, not probed).
//!
//! No Debug: [`PreparedCloudContent`]. What the id of a lease lets its holder do is not known, and
//! the address may hold it.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_two_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The types and the trait are types only, proven by
//! the files that use them; no type has a serde form, because none crosses a wire in one process.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::cloud_content::CloudContentBundle;
use zc_shared::errors::SharedError;
use zc_shared::marketing_touch::MarketingAsset;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// Which medium of an asset is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishedMediaKind {
    Image,
    Video,
}

/// What [`ICloudContentService::prepare`] answers.
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedCloudContent {
    /// Handed to [`ICloudContentService::release`] when the content is no longer shown.
    pub lease_id: String,
    pub url: String,
    pub cache_hit: bool,
}

pub trait ICloudContentService: Send + Sync {
    fn read_published_media(
        &self,
        asset: &MarketingAsset,
        kind: PublishedMediaKind,
        cancel: &CancelToken,
    ) -> Result<String, SharedError>;

    fn prepare(
        &self,
        bundle: &CloudContentBundle,
        cancel: &CancelToken,
    ) -> Result<PreparedCloudContent, SharedError>;

    fn release(&self, lease_id: &str) -> Result<(), SharedError>;
}

pub const I_CLOUD_CONTENT_SERVICE: ServiceDescriptor<dyn ICloudContentService> =
    create_service_descriptor(ServiceChannels::CloudContent.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_CLOUD_CONTENT_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_two_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "cloud-content/cloudContent.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_CLOUD_CONTENT_SERVICE.channel_name
        );
    }
}
