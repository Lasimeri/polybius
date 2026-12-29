//! Port of `packages/services/src/settings-sync/types.ts` (30 lines).
//!
//! What the import of another agent's settings finds, what it is told to take over, and what came
//! of one such task. The original's union of the three ends of a task is the shared
//! [`SettingsSyncTaskImportStatus`]; its counts are whole numbers here.
//!
//! No Debug: [`SettingsSyncSourceItem`], [`SettingsSyncSourceCategory`] and
//! [`SettingsSyncSourceDiscovery`] hold names out of a user's own settings.
//!
//! Types only, proven by the files that use them.

use serde::{Deserialize, Serialize};
use zc_shared::settings_sync::{
    SettingsSyncAgent, SettingsSyncCategory, SettingsSyncTaskImportStatus,
};

/// One thing that can be taken over.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsSyncSourceItem {
    pub id: String,
    pub label: String,
}

/// What was found of one category.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsSyncSourceCategory {
    pub category: SettingsSyncCategory,
    pub items: Vec<SettingsSyncSourceItem>,
}

/// What was found of one agent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsSyncSourceDiscovery {
    pub agent: SettingsSyncAgent,
    pub discovered: bool,
    pub categories: Vec<SettingsSyncSourceCategory>,
}

/// The import of one category of one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncImportTask {
    pub agent: SettingsSyncAgent,
    pub category: SettingsSyncCategory,
    pub discovered_count: u64,
}

/// What came of one import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncTaskResult {
    pub status: SettingsSyncTaskImportStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_count: Option<u64>,
}
