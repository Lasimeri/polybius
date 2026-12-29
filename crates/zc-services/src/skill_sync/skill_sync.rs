//! Port of `packages/services/src/skill-sync/skillSync.ts` (30 lines): the contract of the service
//! that carries a user's skills from one machine to another.
//!
//! A method takes the members of its input one by one: `list_remote_user_skill_statuses` the
//! directory names and the optional skills, `export_skills_archive` the ids, `import_skills_archive`
//! the archive. Name of the port for what the original writes in place:
//! [`RemoteSkillStatusQuery`].
//!
//! DIFFERENCE. The original's import has a member `overwrite?: false`, whose type allows only false
//! or nothing. It is left out here: an import through this contract never overwrites, and no caller
//! can ask for it.
//!
//! CANCEL TOKENS. The original has no signal here. Three methods take a token:
//! `list_remote_user_skill_statuses`, `check_remote_user_skill_write_access` and
//! `import_skills_archive` (another machine, judged). `list_local_user_skill_candidates` and
//! `export_skills_archive` take none: they read local files (judged).
//!
//! [`RemoteSkillStatusQuery`] has a debug text: it holds two names.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_five_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The type and the trait are types only,
//! proven by the files that use them; the type has no serde form, because it crosses no wire in
//! one process.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::remote_sync::RemoteSyncWriteAccessResult;
use zc_shared::skill_sync::{
    SkillSyncArchiveExportResult, SkillSyncCandidateListResult, SkillSyncImportResult,
    SkillSyncRemoteStatusResult,
};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// One skill that [`ISkillSyncService::list_remote_user_skill_statuses`] asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteSkillStatusQuery {
    pub directory_name: String,
    pub name: String,
}

pub trait ISkillSyncService: Send + Sync {
    fn list_local_user_skill_candidates(&self)
    -> Result<SkillSyncCandidateListResult, SharedError>;

    fn list_remote_user_skill_statuses(
        &self,
        directory_names: &[String],
        skills: Option<&[RemoteSkillStatusQuery]>,
        cancel: &CancelToken,
    ) -> Result<SkillSyncRemoteStatusResult, SharedError>;

    fn export_skills_archive(
        &self,
        skill_ids: &[String],
    ) -> Result<SkillSyncArchiveExportResult, SharedError>;

    fn check_remote_user_skill_write_access(
        &self,
        cancel: &CancelToken,
    ) -> Result<RemoteSyncWriteAccessResult, SharedError>;

    /// Never overwrites a skill that is there.
    fn import_skills_archive(
        &self,
        archive: &[u8],
        cancel: &CancelToken,
    ) -> Result<SkillSyncImportResult, SharedError>;
}

pub const I_SKILL_SYNC_SERVICE: ServiceDescriptor<dyn ISkillSyncService> =
    create_service_descriptor(ServiceChannels::SkillSync.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_SKILL_SYNC_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_five_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "skill-sync/skillSync.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_SKILL_SYNC_SERVICE.channel_name
        );
    }
}
