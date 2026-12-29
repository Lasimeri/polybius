//! Port of `packages/services/src/git/git.ts` (55 lines): the service of a workspace's repository.
//!
//! CANCEL TOKENS. The original has no signal here. Every method takes a token: each is asked of the
//! git program, `push` also of another machine and `generate_commit_message` of a model (judged
//! from the contract, not read in the service). What a firing may not tear, a commit for one, is
//! for the service's own file to settle.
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
    GitBranchComparison, GitBranchMutationResult, GitChangesRequest, GitCommitGraphRequest,
    GitCommitGraphResult, GitCommitRequest, GitCommitResult, GitCreateBranchRequest, GitDiffQuery,
    GitDiffResult, GitDiscardPathsRequest, GitFileChange, GitGenerateCommitMessageRequest,
    GitGenerateCommitMessageResult, GitIdentity, GitIgnoredPathsRequest, GitLocalBranchListResult,
    GitPathMutationRequest, GitPushRequest, GitPushResult, GitRefreshRequest, GitRefreshResult,
    GitRepositoryRequest, GitRepositorySummary, GitSwitchBranchRequest, GitWorkspaceRepositoryInfo,
};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait IGitService: Send + Sync {
    fn get_repository_summary(
        &self,
        params: &GitRepositoryRequest,
        cancel: &CancelToken,
    ) -> Result<GitRepositorySummary, SharedError>;

    fn get_workspace_repository_info(
        &self,
        params: &GitRepositoryRequest,
        cancel: &CancelToken,
    ) -> Result<GitWorkspaceRepositoryInfo, SharedError>;

    fn get_local_branches(
        &self,
        params: &GitRepositoryRequest,
        cancel: &CancelToken,
    ) -> Result<GitLocalBranchListResult, SharedError>;

    fn get_commit_graph(
        &self,
        params: &GitCommitGraphRequest,
        cancel: &CancelToken,
    ) -> Result<GitCommitGraphResult, SharedError>;

    fn switch_branch(
        &self,
        params: &GitSwitchBranchRequest,
        cancel: &CancelToken,
    ) -> Result<GitBranchMutationResult, SharedError>;

    fn create_branch_and_switch(
        &self,
        params: &GitCreateBranchRequest,
        cancel: &CancelToken,
    ) -> Result<GitBranchMutationResult, SharedError>;

    fn get_changes(
        &self,
        params: &GitChangesRequest,
        cancel: &CancelToken,
    ) -> Result<Vec<GitFileChange>, SharedError>;

    fn get_ignored_paths(
        &self,
        params: &GitIgnoredPathsRequest,
        cancel: &CancelToken,
    ) -> Result<Vec<String>, SharedError>;

    fn get_diff(
        &self,
        params: &GitDiffQuery,
        cancel: &CancelToken,
    ) -> Result<GitDiffResult, SharedError>;

    fn get_branch_comparison(
        &self,
        params: &GitRepositoryRequest,
        cancel: &CancelToken,
    ) -> Result<GitBranchComparison, SharedError>;

    fn stage_paths(
        &self,
        params: &GitPathMutationRequest,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn unstage_paths(
        &self,
        params: &GitPathMutationRequest,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn discard_paths(
        &self,
        params: &GitDiscardPathsRequest,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn generate_commit_message(
        &self,
        params: &GitGenerateCommitMessageRequest,
        cancel: &CancelToken,
    ) -> Result<GitGenerateCommitMessageResult, SharedError>;

    fn commit(
        &self,
        params: &GitCommitRequest,
        cancel: &CancelToken,
    ) -> Result<GitCommitResult, SharedError>;

    fn push(
        &self,
        params: &GitPushRequest,
        cancel: &CancelToken,
    ) -> Result<GitPushResult, SharedError>;

    fn get_identity(
        &self,
        params: &GitRepositoryRequest,
        cancel: &CancelToken,
    ) -> Result<GitIdentity, SharedError>;

    fn refresh(
        &self,
        params: &GitRefreshRequest,
        cancel: &CancelToken,
    ) -> Result<GitRefreshResult, SharedError>;
}

pub const I_GIT_SERVICE: ServiceDescriptor<dyn IGitService> =
    create_service_descriptor(ServiceChannels::Git.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_GIT_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_three_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "git/git.ts")
            .expect("the record holds the row");
        assert_eq!(row["descriptor"]["channelName"], I_GIT_SERVICE.channel_name);
    }
}
