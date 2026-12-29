//! Port of `packages/services/src/marketing-touch/marketingTouch.ts` (15 lines): the contract of
//! the campaigns that a vendor shows in the program.
//!
//! WHAT STANDS BEHIND IT. `report` hands on what a user did with a campaign of the vendor. THE
//! SERVICE BEHIND THIS CONTRACT IS NOT PORTED AND IS FOR THE OWNER: the project's rule against
//! telemetry and the ban on account features both reach it. This file names no host and opens
//! nothing, and nothing in the port calls `report`.
//!
//! `query` takes the one member of its input, the locale. Names of the port for what the original
//! writes in place: [`MarketingTouchQueryResult`] (`MarketingTouchSnapshot & { scope: string }`:
//! the snapshot and the scope beside it), [`MarketingTouchReport`], [`MarketingTouchActionType`].
//! The locale is [`MarketingLanguage`], which has the same two values.
//!
//! CANCEL TOKENS. The original has no signal here. Both methods take a token: they wait on another
//! machine (judged from their names, the service is not read).
//!
//! No Debug: [`MarketingTouchQueryResult`] and [`MarketingTouchReport`]. What a scope gives access
//! to is not known, so it is treated as what it may be.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_four_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The types and the trait are types only,
//! proven by the files that use them; no type has a serde form, because none crosses a wire in one
//! process.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::marketing_touch::{MarketingLanguage, MarketingTouchSnapshot};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// What a user did with a campaign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketingTouchActionType {
    Confirm,
    Cancel,
}

/// What [`IMarketingTouchService::query`] answers.
#[derive(Clone, PartialEq)]
pub struct MarketingTouchQueryResult {
    pub snapshot: MarketingTouchSnapshot,
    /// Handed back with a report.
    pub scope: String,
}

/// What [`IMarketingTouchService::report`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct MarketingTouchReport {
    pub locale: MarketingLanguage,
    pub scope: String,
    pub campaign_id: String,
    pub action_type: MarketingTouchActionType,
}

pub trait IMarketingTouchService: Send + Sync {
    /// Asks for the campaigns of a language.
    fn query(
        &self,
        locale: MarketingLanguage,
        cancel: &CancelToken,
    ) -> Result<MarketingTouchQueryResult, SharedError>;

    /// Hands on what a user did with a campaign.
    fn report(
        &self,
        report: &MarketingTouchReport,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;
}

pub const I_MARKETING_TOUCH_SERVICE: ServiceDescriptor<dyn IMarketingTouchService> =
    create_service_descriptor(ServiceChannels::MarketingTouch.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_MARKETING_TOUCH_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_four_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "marketing-touch/marketingTouch.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_MARKETING_TOUCH_SERVICE.channel_name
        );
    }
}
