//! Port of `packages/services/src/onboarding/onboardingRecord.ts` (78 lines): the contract of the
//! service that keeps what a user answered in the introduction.
//!
//! THE SIGNED-IN USER. This file holds no login logic. The id of the user comes from a closure that
//! is handed in ([`CreateOnboardingRecordServiceOptions::load_user_id`]); None is "nobody is signed
//! in", and the records of that state are the anonymous ones.
//!
//! Names of the port for what the original writes in place: [`OnboardingRecordPreferencesPatch`],
//! [`LoadUserId`], [`HasExistingLocalTask`]. A member of that patch has three cases, because the
//! original's is a `Partial` over members that can be null: a value, null (the page was skipped)
//! and absent (nothing is changed).
//!
//! CANCEL TOKENS. The original has no signal here and no method takes a token: the record is a
//! local file (judged).
//!
//! No Debug: [`CreateOnboardingRecordServiceOptions`]. It holds two closures, and one of them
//! answers a user's id.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_four_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The types and the trait are types only,
//! proven by the files that use them; no type has a serde form, because none crosses a wire in one
//! process.

use std::sync::Arc;

use zc_json::Maybe;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
pub use zc_shared::onboarding_record::{
    OnboardingDecision, OnboardingRecordEntry, OnboardingRecordEntryInput, OnboardingRecordFile,
};
use zc_shared::protocol::OnboardingOccupation;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// The settings that are filled from the record when the signed-in user changes. While the program
/// runs, the settings alone say what holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnboardingSettingsSyncPatch {
    pub onboarding_occupation: Option<OnboardingOccupation>,
    pub proactive_suggestions_enabled: Option<bool>,
    pub memory_enabled: Option<bool>,
}

/// What [`IOnboardingRecordService::update_record_preferences`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnboardingRecordPreferencesPatch {
    pub memory_enabled: Maybe<bool>,
    pub proactive_suggestions_enabled: Maybe<bool>,
}

pub trait IOnboardingRecordService: Send + Sync {
    /// Adds the record of one finished introduction. A file that is not there is made, and
    /// `device_mid` is fixed in it: from then on the value in the file is the one that holds. The
    /// service fills in the user's id by the present state of the login; a caller does not pass it.
    fn append_record(
        &self,
        device_mid: &str,
        entry: &OnboardingRecordEntryInput,
    ) -> Result<(), SharedError>;

    /// True when the present user (signed in: the user's id; with an API key or not signed in:
    /// none) has no record, or when there is no file.
    fn should_onboard(&self, device_mid: &str) -> Result<bool, SharedError>;

    /// Keeps "dismissed" when the user closes the first introduction. Does nothing when there is an
    /// answer already.
    fn dismiss_onboarding(&self, device_mid: &str) -> Result<(), SharedError>;

    /// A login takes over the anonymous record: when the present user has no entry and there is an
    /// anonymous one, that one is handed to the user. It is rewritten and not copied, so that one
    /// introduction never makes two entries that would falsify a count of the uploaded records.
    /// Whoever answered before signing in is then not taken for a new user; that the anonymous
    /// state has no record afterwards and asks again is expected. Does nothing when nobody is
    /// signed in or an entry is there, however often it is called.
    fn claim_anonymous_record(&self) -> Result<(), SharedError>;

    /// The present user's latest answers, to fill the introduction when it is opened again. None
    /// when there is no record.
    fn get_latest_entry(&self) -> Result<Option<OnboardingRecordEntry>, SharedError>;

    /// Carries the present user's latest answers back into the settings, so that another account
    /// gets its own occupation and preferences and the suggestions follow. A member that the record
    /// holds as null, because its page was skipped, is filled with the careful default (occupation
    /// `other`, preference off), as skipping in the introduction does. The settings stay as they
    /// are when the user has no record.
    fn sync_settings_from_record(&self)
    -> Result<Option<OnboardingSettingsSyncPatch>, SharedError>;

    /// Writes a preference that the user changed by hand back into the record, which keeps the
    /// user's latest preferences: a change of account then does not bring a switch back that was
    /// turned off. Does nothing when the present user has no entry.
    fn update_record_preferences(
        &self,
        patch: &OnboardingRecordPreferencesPatch,
    ) -> Result<(), SharedError>;

    /// The whole file of records (for a later upload to a server). None when there is no file.
    fn get_records(&self) -> Result<Option<OnboardingRecordFile>, SharedError>;

    /// Removes the file of records (for debugging).
    fn clear_records(&self) -> Result<(), SharedError>;
}

/// Answers the id of the signed-in user, or None when nobody is signed in.
pub type LoadUserId = Box<dyn Fn() -> Result<Option<String>, SharedError> + Send + Sync>;

/// Answers whether this computer holds a task already.
pub type HasExistingLocalTask = Box<dyn Fn() -> Result<bool, SharedError> + Send + Sync>;

/// What the factory of the service is given. How the user's id is found is handed in.
pub struct CreateOnboardingRecordServiceOptions {
    pub load_user_id: LoadUserId,
    pub has_existing_local_task: HasExistingLocalTask,
}

pub type OnboardingRecordServiceFactory = Arc<
    dyn Fn(CreateOnboardingRecordServiceOptions) -> Arc<dyn IOnboardingRecordService> + Send + Sync,
>;

pub const I_ONBOARDING_RECORD_SERVICE: ServiceDescriptor<dyn IOnboardingRecordService> =
    create_service_descriptor(ServiceChannels::OnboardingRecord.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_ONBOARDING_RECORD_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_four_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "onboarding/onboardingRecord.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_ONBOARDING_RECORD_SERVICE.channel_name
        );
    }
}
