//! Port of `packages/services/src/data-root/types.ts` (75 lines): the states of the data root and
//! the results of its initialization.
//!
//! The state machine: normal is used as it is; absent asks the desktop for a decision when there
//! is an old root and is initialized otherwise; unowned and corrupt are decided or backed up out
//! of the way, never silently reused.
//!
//! Deviation (ruling R-ROOT-5, lanes/t23/STATUS.md): an unowned root whose marker file is
//! MISSING is adopted in place ([`DataRootInitializedBy::Adoption`]).
//!
//! `DataRootInitOptions` is not read by any file of the original; it is kept as data.

use serde::Serialize;
use zc_shared::data_root::{DataRootManifest, DataRootManifestCreatedBy};

/// Why a root is unowned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnownedReason {
    /// `"manifest-missing"`
    ManifestMissing,
    /// `"product-mismatch"`
    ProductMismatch,
}

/// Why a root is corrupt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CorruptReason {
    /// `"manifest-unreadable"`
    ManifestUnreadable,
    /// `"schema-unsupported"`
    SchemaUnsupported,
}

/// `DataRootStatus`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum DataRootStatus {
    /// `"normal"`
    Normal {
        /// `manifest`.
        manifest: DataRootManifest,
    },
    /// `"absent"`
    Absent,
    /// `"unowned"`
    Unowned {
        /// `reason`.
        reason: UnownedReason,
        /// `rootDir`.
        root_dir: String,
    },
    /// `"corrupt"`
    Corrupt {
        /// `reason`.
        reason: CorruptReason,
        /// `rootDir`.
        root_dir: String,
    },
}

impl DataRootStatus {
    /// The `kind` string.
    pub fn kind(&self) -> &'static str {
        match self {
            DataRootStatus::Normal { .. } => "normal",
            DataRootStatus::Absent => "absent",
            DataRootStatus::Unowned { .. } => "unowned",
            DataRootStatus::Corrupt { .. } => "corrupt",
        }
    }

    /// Whether the root exists and carries no marker file (it is adopted).
    pub fn is_unmarked(&self) -> bool {
        matches!(
            self,
            DataRootStatus::Unowned {
                reason: UnownedReason::ManifestMissing,
                ..
            }
        )
    }
}

/// `DataRootNonInteractiveAction`: what an entry without a decision window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DataRootNonInteractiveAction {
    /// `"fresh"`
    Fresh,
    /// `"migrate"`
    Migrate,
    /// `"fail"`
    Fail,
}

/// `DataRootInitOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRootInitOptions {
    /// `baseDir`: `get_data_base_dir()` when absent.
    pub base_dir: Option<String>,
    /// `createdBy`.
    pub created_by: DataRootManifestCreatedBy,
    /// `appVersion`.
    pub app_version: String,
    /// `interactive`: the desktop's mode, where a conflict is pending until the decision window
    /// answers; false applies `action` at once.
    pub interactive: bool,
    /// `action`: fresh (backup out of the way and a new root) when absent.
    pub action: Option<DataRootNonInteractiveAction>,
}

/// `initializedBy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DataRootInitializedBy {
    /// `"fresh"`
    Fresh,
    /// `"migration"`
    Migration,
    /// Not in the original: the marker was written into an existing root without one.
    Adoption,
}

/// `DataRootInitResult`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum DataRootInitResult {
    /// `"ready"`
    Ready {
        /// `baseDir`.
        base_dir: String,
        /// `status`: normal.
        status: DataRootStatus,
    },
    /// `"initialized"`
    Initialized {
        /// `baseDir`.
        base_dir: String,
        /// `initializedBy`.
        initialized_by: DataRootInitializedBy,
        /// `forfeitedRoot`: where a conflicting root was backed up.
        #[serde(skip_serializing_if = "Option::is_none")]
        forfeited_root: Option<String>,
    },
    /// `"pending"`
    Pending {
        /// `baseDir`.
        base_dir: String,
        /// `status`: absent, unowned or corrupt.
        status: DataRootStatus,
    },
}

/// `LegacyDataRootCandidate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyDataRootCandidate {
    /// `baseDir`.
    pub base_dir: String,
    /// `legacyRoot`: the old root under `baseDir`.
    pub legacy_root: String,
    /// `isPrimaryBase`: the base of this start (the destination); the others are custom bases
    /// found in the old settings file.
    pub is_primary_base: bool,
}

/// `LegacyDataRootCandidateStats`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyDataRootCandidateStats {
    /// `sizeBytes`.
    pub size_bytes: u64,
    /// `modifiedAt`.
    pub modified_at: Option<String>,
    /// `itemCount`.
    pub item_count: u64,
}

/// `DataRootMigrationProgress.phase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DataRootMigrationPhase {
    /// `"preparing"`
    Preparing,
    /// `"copying"`
    Copying,
    /// `"finalizing"`
    Finalizing,
}

/// `DataRootMigrationProgress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRootMigrationProgress {
    /// `phase`.
    pub phase: DataRootMigrationPhase,
    /// `copiedBytes`.
    pub copied_bytes: u64,
    /// `totalBytes`.
    pub total_bytes: Option<u64>,
    /// `currentBaseDir`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_base_dir: Option<String>,
}

/// The `ok: true` side of `DataRootMigrationResult`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRootMigrated {
    /// `migratedBases`.
    pub migrated_bases: Vec<String>,
    /// `manifestPaths`.
    pub manifest_paths: Vec<String>,
}

/// The `ok: false` side of `DataRootMigrationResult`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DataRootMigrationFailure {
    /// `error`.
    pub error: String,
    /// `cancelled`.
    pub cancelled: bool,
}

/// `DataRootMigrationResult`.
pub type DataRootMigrationResult = Result<DataRootMigrated, DataRootMigrationFailure>;
