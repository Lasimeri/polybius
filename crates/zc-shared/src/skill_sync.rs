//! Port of `packages/shared/src/skill-sync.ts`: the shapes of syncing skills to a remote
//! target.

use serde::{Deserialize, Serialize};

/// The outcome of importing one skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillSyncImportStatus {
    /// `"synced"`
    Synced,
    /// `"skipped"`
    Skipped,
    /// `"failed"`
    Failed,
}

/// The error code of a sync that exceeds a size limit.
pub const SKILL_SYNC_SIZE_LIMIT_ERROR_CODE: &str = "SKILL_SYNC_SIZE_LIMIT_EXCEEDED";

/// Where the size limit was hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillSyncSizeLimitPhase {
    /// `"selected-content"`
    SelectedContent,
    /// `"archive"`
    Archive,
    /// `"extracted-content"`
    ExtractedContent,
}

/// The data of a size-limit error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSyncSizeLimitErrorData {
    /// The size found.
    pub actual_bytes: u64,
    /// The limit.
    pub max_bytes: u64,
    /// Where the limit was hit.
    pub phase: SkillSyncSizeLimitPhase,
}

/// A skill that can be synced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSyncCandidate {
    /// The skill id.
    pub id: String,
    /// The skill name.
    pub name: String,
    /// The directory name of the skill.
    pub directory_name: String,
    /// The description.
    pub description: String,
    /// The local path.
    pub path: String,
    /// The size of the skill, in bytes.
    pub size_bytes: u64,
}

/// The candidates and the archive limit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSyncCandidateListResult {
    /// The candidates.
    pub candidates: Vec<SkillSyncCandidate>,
    /// The largest archive, in bytes.
    pub max_archive_bytes: u64,
}

/// Whether a skill directory exists on the remote target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSyncRemoteStatus {
    /// The directory name.
    pub directory_name: String,
    /// Whether it exists.
    pub exists: bool,
    /// The remote path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// The remote statuses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSyncRemoteStatusResult {
    /// One status per directory.
    pub statuses: Vec<SkillSyncRemoteStatus>,
}

/// One skill of an exported archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSyncArchiveSkill {
    /// The skill id.
    pub id: String,
    /// The skill name.
    pub name: String,
    /// The directory name.
    pub directory_name: String,
}

/// An exported archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSyncArchiveExportResult {
    /// The archive bytes (`Uint8Array`).
    pub archive: Vec<u8>,
    /// The archive size.
    pub archive_bytes: u64,
    /// The skills in the archive.
    pub skills: Vec<SkillSyncArchiveSkill>,
}

/// The outcome for one imported skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSyncImportResultItem {
    /// The skill name.
    pub name: String,
    /// The directory name.
    pub directory_name: String,
    /// The outcome.
    pub status: SkillSyncImportStatus,
    /// The installed path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The error text of a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The outcomes of an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSyncImportResult {
    /// One outcome per skill.
    pub results: Vec<SkillSyncImportResultItem>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn import_result_round_trips() {
        let value = json!({"results": [
            {"name": "a", "directoryName": "a", "status": "synced", "path": "/r/a"},
            {"name": "b", "directoryName": "b", "status": "failed", "error": "too big"}
        ]});
        let typed: SkillSyncImportResult =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        let data = json!({"actualBytes": 10, "maxBytes": 5, "phase": "extracted-content"});
        let typed: SkillSyncSizeLimitErrorData =
            serde_json::from_value(data.clone()).expect("deserializes");
        assert_eq!(typed.phase, SkillSyncSizeLimitPhase::ExtractedContent);
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), data);
    }
}
