//! Port of `packages/services/src/git/gitCheckpoint.ts` (22 lines): the service of a repository's
//! checkpoints.
//!
//! CANCEL TOKENS. The original has no signal here. Every method takes a token: each is asked of the
//! git program (judged from the contract, not read in the service). What a firing may not tear, a
//! restore for one, is for the service's own file to settle.
//!
//! The file has no type of its own.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_three_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The trait is a type only, proven by the
//! files that use it.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::git::{
    GitCheckpointDiff, GitCheckpointDiffQuery, GitCheckpointMeta, GitCheckpointRequest,
    GitCheckpointRestoreQuery, GitCheckpointRestoreResult, GitRepositoryRequest,
};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait IGitCheckpointService: Send + Sync {
    fn create_checkpoint(
        &self,
        params: &GitRepositoryRequest,
        cancel: &CancelToken,
    ) -> Result<GitCheckpointMeta, SharedError>;

    fn diff_checkpoints(
        &self,
        params: &GitCheckpointDiffQuery,
        cancel: &CancelToken,
    ) -> Result<GitCheckpointDiff, SharedError>;

    fn restore_between_checkpoints(
        &self,
        params: &GitCheckpointRestoreQuery,
        cancel: &CancelToken,
    ) -> Result<GitCheckpointRestoreResult, SharedError>;

    fn delete_checkpoint(
        &self,
        params: &GitCheckpointRequest,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;
}

pub const I_GIT_CHECKPOINT_SERVICE: ServiceDescriptor<dyn IGitCheckpointService> =
    create_service_descriptor(ServiceChannels::GitCheckpoint.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_GIT_CHECKPOINT_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_three_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "git/gitCheckpoint.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_GIT_CHECKPOINT_SERVICE.channel_name
        );
    }
}
