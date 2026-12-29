//! Port of `packages/services/src/skills/skills.ts` (48 lines): the contract of the service that
//! lists, switches, copies and removes the skills of a workspace and of a user.
//!
//! `list` takes the members of its input one by one. Names of the port for what the original
//! writes in place: [`SetSkillEnabledParams`], [`BuildSkillsPromptContextParams`] and
//! [`SkillTarget`], which serves `copy_to_common`, `remove_from_common` and `delete_skill`, for
//! their inputs have the same members. AN ANSWER WITH ONE MEMBER: the original's `copyToCommon`
//! answers `{ newPath }`, the port the text of that member.
//!
//! The original's comments (lines 25, 31 and 39) write the common directory with the original's
//! own name; here it is the skills directory of this program.
//!
//! CANCEL TOKENS. The original has no signal here and no method takes a token: they read and write
//! local files (judged, the service is not read).
//!
//! No Debug: [`BuildSkillsPromptContextParams`]. It holds the prompt that a user wrote.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_five_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The types and the trait are types only,
//! proven by the files that use them; no type has a serde form, because none crosses a wire in one
//! process.

use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::skills_types::{SkillScope, SkillsListResult, SkillsPromptContext};
use zc_shared::zcode_task_types_core::ZCodeProvider;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// What [`ISkillsService::set_enabled`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetSkillEnabledParams {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub provider: Option<ZCodeProvider>,
    pub scope: Option<SkillScope>,
    pub skill_id: String,
    pub enabled: bool,
}

/// What [`ISkillsService::build_prompt_context`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct BuildSkillsPromptContextParams {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub provider: Option<ZCodeProvider>,
    pub prompt: String,
}

/// The skill that [`ISkillsService::copy_to_common`], [`ISkillsService::remove_from_common`] and
/// [`ISkillsService::delete_skill`] are given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillTarget {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub skill_id: String,
}

pub trait ISkillsService: Send + Sync {
    fn list(
        &self,
        workspace_path: &str,
        workspace_identity: Option<&str>,
        provider: Option<ZCodeProvider>,
    ) -> Result<SkillsListResult, SharedError>;

    fn set_enabled(&self, params: &SetSkillEnabledParams) -> Result<(), SharedError>;

    fn build_prompt_context(
        &self,
        params: &BuildSkillsPromptContextParams,
    ) -> Result<SkillsPromptContext, SharedError>;

    /// Copies a skill into the skills directory of this program and answers the path of the new
    /// one.
    fn copy_to_common(&self, target: &SkillTarget) -> Result<String, SharedError>;

    /// Removes a skill from the skills directory of this program. Holds only for a skill that lies
    /// there.
    fn remove_from_common(&self, target: &SkillTarget) -> Result<(), SharedError>;

    /// Deletes a local skill: the directory it lies in. Only a skill of the workspace or of the
    /// user; one of a plugin is refused. An implementation must refuse every path that does not lie
    /// under the skills directory of this program or under `.agents/skills`.
    fn delete_skill(&self, target: &SkillTarget) -> Result<(), SharedError>;
}

pub const I_SKILLS_SERVICE: ServiceDescriptor<dyn ISkillsService> =
    create_service_descriptor(ServiceChannels::Skills.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_SKILLS_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_five_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "skills/skills.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_SKILLS_SERVICE.channel_name
        );
    }
}
