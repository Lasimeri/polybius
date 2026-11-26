//! Port of `packages/shared/src/storage.ts`: the shared types of storage management (the
//! "Storage" tab of the resource manager).
//!
//! The data comes from the StorageService owned by the main process and reaches the resource
//! manager renderer through the preload `window.resourceManager.storage`; the storage module of
//! the services layer and the UI both refer only to the types here.
//!
//! The promise-returning interfaces are traits with blocking methods that return
//! `Result<_, SharedError>`; a subscription returns its unsubscribe function as a boxed closure.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::errors::SharedError;

/// The two data roots: `.zcode` in the user's home directory, and `.zcode` under the "data
/// storage path".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StorageRootId {
    /// `"home"`
    Home,
    /// `"dataBaseDir"`
    DataBaseDir,
}

/// Every storage category, in display order.
pub const STORAGE_CATEGORY_IDS: [StorageCategoryId; 11] = [
    StorageCategoryId::SessionStore,
    StorageCategoryId::SubagentTranscripts,
    StorageCategoryId::ToolOutputs,
    StorageCategoryId::ModelTrajectory,
    StorageCategoryId::DevTraces,
    StorageCategoryId::Logs,
    StorageCategoryId::Backups,
    StorageCategoryId::Exports,
    StorageCategoryId::Runtimes,
    StorageCategoryId::Config,
    StorageCategoryId::Other,
];

/// One of [`STORAGE_CATEGORY_IDS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StorageCategoryId {
    /// `"sessionStore"`
    SessionStore,
    /// `"subagentTranscripts"`
    SubagentTranscripts,
    /// `"toolOutputs"`
    ToolOutputs,
    /// `"modelTrajectory"`
    ModelTrajectory,
    /// `"devTraces"`
    DevTraces,
    /// `"logs"`
    Logs,
    /// `"backups"`
    Backups,
    /// `"exports"`
    Exports,
    /// `"runtimes"`
    Runtimes,
    /// `"config"`
    Config,
    /// `"other"`
    Other,
}

/// The placeholder path of the folded item when the entries exceed their limit; the UI shows it
/// as "the remaining N items".
pub const STORAGE_MORE_ENTRIES_PATH: &str = "\u{2026}";

/// `none`: no cleaning; `safe`: cleans directly; `confirm`: needs a second confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StorageCleanability {
    /// `"none"`
    None,
    /// `"safe"`
    Safe,
    /// `"confirm"`
    Confirm,
}

/// Scan input: a root directory resolved by the RootsResolverPort.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageRootSpec {
    /// Which root.
    pub id: StorageRootId,
    /// The root directory.
    pub path: String,
    /// Whether a custom data storage path is enabled; when it is, the v2 under the home root is
    /// an old copy and counts as "other".
    pub has_custom_data_base_dir: bool,
}

/// One physical volume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageVolume {
    /// A stable key of the physical volume (`stat().dev`); roots with the same key share one
    /// disk card.
    pub device_id: String,
    /// The mount point path on macOS and Linux, the drive root on Windows.
    pub mount_point: String,
    /// The volume size.
    pub total_bytes: u64,
    /// The free space.
    pub free_bytes: u64,
}

/// The usage of one entry below a category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageEntryUsage {
    /// The path relative to the root.
    pub relative_path: String,
    /// The bytes used.
    pub bytes: u64,
    /// The number of files.
    pub file_count: u64,
}

/// The usage of one category in one root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCategoryUsage {
    /// Which category.
    pub id: StorageCategoryId,
    /// The bytes used.
    pub bytes: u64,
    /// The number of files.
    pub file_count: u64,
    /// How the category can be cleaned.
    pub cleanability: StorageCleanability,
    /// The drill-down: aggregated to the level below the paths the rules matched, by bytes
    /// descending, with a count limit.
    pub entries: Vec<StorageEntryUsage>,
}

/// The usage of one root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageRootUsage {
    /// Which root.
    pub id: StorageRootId,
    /// The root directory.
    pub path: String,
    /// `null` when statfs failed: only the usage is shown, not the disk capacity.
    pub volume: Option<StorageVolume>,
    /// The bytes used.
    pub bytes: u64,
    /// The number of files.
    pub file_count: u64,
    /// The categories.
    pub categories: Vec<StorageCategoryUsage>,
}

/// The state of a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StorageScanStatus {
    /// `"scanning"`
    Scanning,
    /// `"complete"`
    Complete,
    /// `"cancelled"`
    Cancelled,
    /// `"failed"`
    Failed,
}

/// A local error on one path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoragePathError {
    /// The path.
    pub path: String,
    /// The error code (`EACCES`, `ENOENT`, ...).
    pub code: String,
}

/// A snapshot of a scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsageSnapshot {
    /// The scan job.
    pub job_id: String,
    /// The scan state.
    pub status: StorageScanStatus,
    /// When the scan started (ms since the epoch).
    pub started_at: i64,
    /// When the scan finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    /// The roots.
    pub roots: Vec<StorageRootUsage>,
    /// Local errors such as EACCES or ENOENT, which do not stop the scan.
    pub errors: Vec<StoragePathError>,
}

/// A request to clean one category of one root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCleanRequest {
    /// The root.
    pub root_id: StorageRootId,
    /// The category.
    pub category_id: StorageCategoryId,
}

/// The result of a clean.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCleanResult {
    /// The bytes freed.
    pub freed_bytes: u64,
    /// The files deleted.
    pub deleted_count: u64,
    /// The files protection rules skipped (such as today's log, session directories of the last
    /// 24 h).
    pub skipped_count: u64,
    /// The paths that failed.
    pub failures: Vec<StoragePathError>,
}

/// The volume view: the roots on one physical volume grouped together, for the disk cards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageVolumeGroup {
    /// `dev:<deviceId>`; a root whose probe failed is a group of its own keyed `path:<path>`.
    pub key: String,
    /// The volume, `null` when the probe failed.
    pub volume: Option<StorageVolume>,
    /// The roots, in input order.
    pub roots: Vec<StorageRootUsage>,
    /// The bytes of all roots.
    pub bytes: u64,
}

/// Groups roots by physical volume: roots with the same device id share a group; a root whose
/// probe failed is a group of its own. Pure: roots keep their input order inside a group, groups
/// are sorted by bytes descending (stable).
pub fn group_storage_roots_by_volume(roots: &[StorageRootUsage]) -> Vec<StorageVolumeGroup> {
    let mut groups: Vec<StorageVolumeGroup> = Vec::new();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    for root in roots {
        let key = match &root.volume {
            Some(volume) => format!("dev:{}", volume.device_id),
            None => format!("path:{}", root.path),
        };
        if let Some(&index) = index_by_key.get(&key) {
            let group = &mut groups[index];
            group.roots.push(root.clone());
            group.bytes += root.bytes;
            continue;
        }
        index_by_key.insert(key.clone(), groups.len());
        groups.push(StorageVolumeGroup {
            key,
            volume: root.volume.clone(),
            roots: vec![root.clone()],
            bytes: root.bytes,
        });
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.bytes));
    groups
}

/// The result of [`StorageManagementApi::start_scan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStartScanResult {
    /// The new scan job.
    pub job_id: String,
}

/// The command surface shared by the storage service of the main process and the renderer
/// bridge.
pub trait StorageManagementApi: Send + Sync {
    /// Starts a scan; a job in progress is cancelled first.
    fn start_scan(&self) -> Result<StorageStartScanResult, SharedError>;
    /// Cancels the given job; a no-op for any job but the current one.
    fn cancel_scan(&self, job_id: &str) -> Result<(), SharedError>;
    /// The latest snapshot (in progress or finished), `None` when nothing was ever scanned.
    fn get_snapshot(&self) -> Result<Option<StorageUsageSnapshot>, SharedError>;
    /// Cleans by category; the caller is responsible for the second confirmation. Calling it
    /// during a scan cancels the scan first.
    fn clean(&self, request: StorageCleanRequest) -> Result<StorageCleanResult, SharedError>;
}

/// A listener of scan progress.
pub type StorageScanProgressListener = Box<dyn Fn(&StorageUsageSnapshot) + Send + Sync>;

/// The bridge the preload exposes to the resource manager renderer:
/// `window.resourceManager.storage`.
pub trait StorageManagementBridge: StorageManagementApi {
    /// Progress events: throttled to at most one per 300 ms, each with the complete snapshot;
    /// the terminal state arrives through it too. Returns the unsubscribe function.
    fn subscribe_scan_progress(
        &self,
        listener: StorageScanProgressListener,
    ) -> Box<dyn FnOnce() + Send>;
    /// Reveals the path in the system file manager (it must lie inside a data root; main
    /// checks).
    fn reveal_path(&self, absolute_path: &str) -> Result<(), SharedError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn root(id: StorageRootId, path: &str, device: Option<&str>, bytes: u64) -> StorageRootUsage {
        StorageRootUsage {
            id,
            path: path.to_owned(),
            volume: device.map(|device| StorageVolume {
                device_id: device.to_owned(),
                mount_point: "/".to_owned(),
                total_bytes: 100,
                free_bytes: 50,
            }),
            bytes,
            file_count: 1,
            categories: Vec::new(),
        }
    }

    #[test]
    fn groups_roots_by_volume_and_sorts_by_bytes() {
        let roots = [
            root(StorageRootId::Home, "/home/u/.zcode", Some("1"), 10),
            root(StorageRootId::DataBaseDir, "/data/.zcode", None, 15),
            root(StorageRootId::DataBaseDir, "/mnt/.zcode", Some("1"), 7),
        ];
        let groups = group_storage_roots_by_volume(&roots);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].key, "dev:1");
        assert_eq!(groups[0].bytes, 17);
        assert_eq!(groups[0].roots[1].path, "/mnt/.zcode");
        assert_eq!(groups[1].key, "path:/data/.zcode");
        assert_eq!(groups[1].volume, None);
    }

    #[test]
    fn snapshot_round_trips() {
        let value = json!({
            "jobId": "j",
            "status": "complete",
            "startedAt": 1,
            "finishedAt": 2,
            "roots": [{
                "id": "dataBaseDir",
                "path": "/d",
                "volume": null,
                "bytes": 3,
                "fileCount": 1,
                "categories": [{
                    "id": "subagentTranscripts",
                    "bytes": 3,
                    "fileCount": 1,
                    "cleanability": "confirm",
                    "entries": [{"relativePath": STORAGE_MORE_ENTRIES_PATH, "bytes": 3, "fileCount": 1}]
                }]
            }],
            "errors": [{"path": "/x", "code": "EACCES"}]
        });
        let typed: StorageUsageSnapshot =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
    }
}
