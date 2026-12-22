//! Port of `apps/zcode-cli/packages/adapters/src/storage/workspace-hook-trust-store.ts`: the
//! file-backed Workspace Hook trust store (`<storage>/security/workspace-hook-trust-v1.json`)
//! with its cross-process lock file, stale lock recovery and atomic writes.
//!
//! Differences from the TypeScript:
//! - The in-process mutation queue (a promise chain) is a mutex held for each operation.
//! - Waits (`LOCK_RETRY_MS`, rename retries) sleep on the store's [`Clock`].
//! - `process.kill(pid, 0)` is the existence of `/proc/<pid>` (no `unsafe` outside the
//!   foundation crates; REQUESTS.md asks zc-libs to expose its `kill(pid, 0)` probe).
//! - The default process start time probe reads `/proc/<pid>/stat` on Linux; on other platforms
//!   it answers "unknown" (`None`), which the stale lock recovery treats as "owner alive" (the
//!   TypeScript's conservative branch; its `ps` / PowerShell probes are not ported).
//! - Test injection points are boxed closures; `renameFile` takes paths and returns an
//!   `io::Result`.

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_contracts::hooks::workspace_hook_trust_store::{
    WorkspaceHookTrustRecord, WorkspaceHookTrustStoreFile, workspace_hook_trust_record_schema,
    workspace_hook_trust_store_file_schema,
};
use zc_rt::{CancelToken, Clock, SystemClock};

use super::session_store::errors::StorageError;

const DEFAULT_LOCK_TIMEOUT_MS: i64 = 5_000;
const DEFAULT_STALE_LOCK_MS: i64 = 30_000;
const LOCK_RETRY_MS: u64 = 10;
const DEFAULT_RENAME_RETRY_DELAYS_MS: [u64; 5] = [50, 100, 200, 400, 800];
const SECURITY_DIRECTORY: &str = "security";
const TRUST_STORE_FILE: &str = "workspace-hook-trust-v1.json";
// The tolerance of process start time comparisons: the second resolution of ps / proc plus
// scheduling delay; 2 s covers it without letting a reused pid through.
const LOCK_START_TIME_TOLERANCE_MS: i64 = 2_000;
const PROC_CLOCK_TICKS_PER_SECOND: f64 = 100.0;

/// The owner metadata written into the lock file.
struct LockOwnerMetadata {
    pid: i64,
    token: String,
    /// The process instance start time (wall ms); the previous lock format lacks it.
    start_time: Option<i64>,
}

/// `os.uptime()` in seconds (`/proc/uptime`).
fn uptime_seconds() -> f64 {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|text| {
            text.split_whitespace()
                .next()
                .and_then(|first| first.parse().ok())
        })
        .unwrap_or(0.0)
}

/// This process's start time in wall ms, cached for the process lifetime (computed as the
/// TypeScript computes it: `Date.now() - uptime() * 1000`).
fn current_process_start_time_ms(clock: &dyn Clock) -> i64 {
    static OWN_START_TIME_MS: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OWN_START_TIME_MS
        .get_or_init(|| (clock.wall_ms() as f64 - uptime_seconds() * 1_000.0).round() as i64)
}

fn own_pid() -> i64 {
    i64::from(std::process::id())
}

/// The start time of the current instance of `pid` (wall ms), or `None` when it cannot be
/// determined. Distinguishes "the original owner is alive" from "the pid was reused" during
/// stale recovery (a bare pid names a process table slot, not an instance).
fn probe_process_start_time_default(pid: i64, clock: &dyn Clock) -> Option<i64> {
    if pid == own_pid() {
        return Some(current_process_start_time_ms(clock));
    }
    if !cfg!(target_os = "linux") {
        return None;
    }
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close = stat.rfind(')')?;
    // After ')' token[0] is the state (field 3); starttime is field 22 -> token[19].
    let tokens: Vec<&str> = stat.get(close + 2..)?.split(' ').collect();
    let ticks = zc_json::number::parse_js_number(tokens.get(19).copied().unwrap_or(""));
    if !ticks.is_finite() {
        return None;
    }
    let boot_ms = clock.wall_ms() as f64 - uptime_seconds() * 1_000.0;
    Some((boot_ms + (ticks * 1_000.0) / PROC_CLOCK_TICKS_PER_SECOND).round() as i64)
}

/// The result of [`FileWorkspaceHookTrustStore::load`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum WorkspaceHookTrustStoreLoadResult {
    /// No store file.
    #[serde(rename = "missing")]
    Missing {
        records: Vec<WorkspaceHookTrustRecord>,
    },
    /// The stored records.
    #[serde(rename = "ok")]
    Ok {
        records: Vec<WorkspaceHookTrustRecord>,
    },
    /// The file did not parse; it was moved aside (fail closed: nothing is trusted).
    #[serde(rename = "corrupt", rename_all = "camelCase")]
    Corrupt {
        records: Vec<WorkspaceHookTrustRecord>,
        recovered_corrupt_path: String,
    },
}

/// A hook run before the rename of an atomic write (tests).
pub type BeforeRenameHook = Box<dyn Fn() -> Result<(), StorageError> + Send + Sync>;
/// The rename of an atomic write (tests).
pub type RenameFileHook = Box<dyn Fn(&Path, &Path) -> io::Result<()> + Send + Sync>;
/// The process start time probe (tests).
pub type ProbeProcessStartTimeHook = Box<dyn Fn(i64) -> Option<i64> + Send + Sync>;
/// The lock owner metadata writer (tests).
pub type WriteLockOwnerMetadataHook = Box<dyn Fn(&mut File, &str) -> io::Result<()> + Send + Sync>;

/// The options of a [`FileWorkspaceHookTrustStore`].
#[derive(Default)]
pub struct FileWorkspaceHookTrustStoreOptions {
    pub file_path: String,
    pub now: Option<Box<dyn Fn() -> i64 + Send + Sync>>,
    pub lock_timeout_ms: Option<i64>,
    pub stale_lock_ms: Option<i64>,
    pub before_rename: Option<BeforeRenameHook>,
    pub rename_file: Option<RenameFileHook>,
    pub rename_retry_delays_ms: Option<Vec<u64>>,
    /// Test injection: the start time of a pid's current instance; default per platform.
    pub probe_process_start_time: Option<ProbeProcessStartTimeHook>,
    /// Test injection: writes the lock owner metadata.
    pub write_lock_owner_metadata: Option<WriteLockOwnerMetadataHook>,
    /// The clock of waits and of the default `now` (Rust only; the system clock when absent).
    pub clock: Option<Arc<dyn Clock>>,
}

/// One digest pair of the current declarations (`compact`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookTrustStoreCurrentEntry {
    pub workspace_identity: String,
    pub hook_declaration_digest: String,
}

/// The options of [`FileWorkspaceHookTrustStore::compact`].
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceHookTrustStoreCompactOptions {
    pub current: Vec<WorkspaceHookTrustStoreCurrentEntry>,
    pub max_age_ms: f64,
    pub max_records: f64,
    pub now: Option<i64>,
}

/// The options of [`FileWorkspaceHookTrustStore::revoke`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceHookTrustStoreRevokeOptions {
    pub workspace_identity: String,
    pub hook_declaration_digests: Option<Vec<String>>,
}

/// Where the store file lives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceHookTrustStorePathOptions {
    pub home_dir: Option<String>,
    pub user_config_path: Option<String>,
}

/// The input of [`FileWorkspaceHookTrustStore::touch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceHookTrustStoreTouchInput {
    pub workspace_identity: String,
    pub hook_declaration_digests: Vec<String>,
    pub used_at: Option<String>,
}

/// `path.resolve(...segments)`: an absolute, normalized path.
fn resolve_path(base: Option<&Path>, path: &Path) -> PathBuf {
    let joined = match base {
        Some(base) => base.join(path),
        None => path.to_path_buf(),
    };
    let absolute = std::path::absolute(&joined).unwrap_or(joined);
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// The store file path: `<storage.dir of the user config, or ~/.polybius>/security/...`.
pub fn resolve_workspace_hook_trust_store_path(
    options: &WorkspaceHookTrustStorePathOptions,
) -> Result<String, StorageError> {
    let home = match &options.home_dir {
        Some(home) => resolve_path(None, Path::new(home)),
        None => resolve_path(
            None,
            &zc_libs::fsx::home_dir()
                .ok_or_else(|| StorageError::error("Could not determine the home directory"))?,
        ),
    };
    let user_config_path = match &options.user_config_path {
        Some(path) => resolve_path(None, Path::new(path)),
        None => resolve_path(
            None,
            &home
                .join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
                .join("cli")
                .join("config.json"),
        ),
    };
    let config = read_user_config(&user_config_path)?;
    let configured = config
        .get("storage")
        .and_then(Value::as_object)
        .and_then(|storage| storage.get("dir"))
        .and_then(Value::as_str)
        .map(|dir| js_trim(dir).to_string())
        .unwrap_or_default();
    let storage_root = if configured.is_empty() {
        home.join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
    } else {
        resolve_trusted_user_path(&configured, &home)
    };
    Ok(storage_root
        .join(SECURITY_DIRECTORY)
        .join(TRUST_STORE_FILE)
        .to_string_lossy()
        .into_owned())
}

/// A store at the resolved default path.
pub fn create_default_file_workspace_hook_trust_store(
    path_options: &WorkspaceHookTrustStorePathOptions,
    options: FileWorkspaceHookTrustStoreOptions,
) -> Result<FileWorkspaceHookTrustStore, StorageError> {
    Ok(create_file_workspace_hook_trust_store(
        FileWorkspaceHookTrustStoreOptions {
            file_path: resolve_workspace_hook_trust_store_path(path_options)?,
            ..options
        },
    ))
}

/// A store at `options.file_path`.
pub fn create_file_workspace_hook_trust_store(
    options: FileWorkspaceHookTrustStoreOptions,
) -> FileWorkspaceHookTrustStore {
    FileWorkspaceHookTrustStore::new(options)
}

/// The Workspace Hook trust store.
pub struct FileWorkspaceHookTrustStore {
    file_path: PathBuf,
    lock_path: PathBuf,
    now: Box<dyn Fn() -> i64 + Send + Sync>,
    lock_timeout_ms: i64,
    stale_lock_ms: i64,
    before_rename: Option<BeforeRenameHook>,
    rename_file: Option<RenameFileHook>,
    rename_retry_delays_ms: Vec<u64>,
    probe_process_start_time: Option<ProbeProcessStartTimeHook>,
    write_lock_owner_metadata: Option<WriteLockOwnerMetadataHook>,
    clock: Arc<dyn Clock>,
    mutation_queue: Mutex<()>,
}

impl std::fmt::Debug for FileWorkspaceHookTrustStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileWorkspaceHookTrustStore")
            .field("file_path", &self.file_path)
            .finish_non_exhaustive()
    }
}

fn io_error(error: &io::Error) -> StorageError {
    let message = match zc_libs::fsx::io_error_code(error) {
        Some(code) => format!("{code}: {error}"),
        None => error.to_string(),
    };
    StorageError::error(message)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// `open(path, "wx", 0o600)`.
fn create_exclusive(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn trust_key(workspace_identity: &str, hook_declaration_digest: &str) -> String {
    format!("{workspace_identity}\u{0}{hook_declaration_digest}")
}

fn record_key(record: &WorkspaceHookTrustRecord) -> String {
    trust_key(&record.workspace_identity, &record.hook_declaration_digest)
}

fn record_timestamp(record: &WorkspaceHookTrustRecord) -> Option<i64> {
    zc_json::date::parse_iso(record.last_used_at.as_deref().unwrap_or(&record.granted_at))
}

fn schema_error(error: zc_schema::SchemaError) -> StorageError {
    StorageError::Error {
        name: "ZodError".to_string(),
        message: error.to_string(),
    }
}

impl FileWorkspaceHookTrustStore {
    /// A store over `options.file_path`.
    pub fn new(options: FileWorkspaceHookTrustStoreOptions) -> FileWorkspaceHookTrustStore {
        let file_path = resolve_path(None, Path::new(&options.file_path));
        let lock_path = PathBuf::from(format!("{}.lock", file_path.to_string_lossy()));
        let clock: Arc<dyn Clock> = options
            .clock
            .unwrap_or_else(|| Arc::new(SystemClock::new()));
        let now_clock = clock.clone();
        FileWorkspaceHookTrustStore {
            file_path,
            lock_path,
            now: options
                .now
                .unwrap_or_else(|| Box::new(move || now_clock.wall_ms())),
            lock_timeout_ms: options.lock_timeout_ms.unwrap_or(DEFAULT_LOCK_TIMEOUT_MS),
            stale_lock_ms: options.stale_lock_ms.unwrap_or(DEFAULT_STALE_LOCK_MS),
            before_rename: options.before_rename,
            rename_file: options.rename_file,
            rename_retry_delays_ms: options
                .rename_retry_delays_ms
                .unwrap_or_else(|| DEFAULT_RENAME_RETRY_DELAYS_MS.to_vec()),
            probe_process_start_time: options.probe_process_start_time,
            write_lock_owner_metadata: options.write_lock_owner_metadata,
            clock,
            mutation_queue: Mutex::new(()),
        }
    }

    fn sleep(&self, ms: u64) -> Result<(), StorageError> {
        self.clock
            .sleep(Duration::from_millis(ms), &CancelToken::new())
            .map_err(|error| StorageError::error(error.to_string()))
    }

    /// Reads the store (a corrupt file is moved aside and reported).
    pub fn load(&self) -> Result<WorkspaceHookTrustStoreLoadResult, StorageError> {
        self.enqueue(|| {
            self.ensure_security_directory()?;
            self.with_lock(|| self.read_current(true))
        })
    }

    /// Adds or replaces records (by workspace identity + declaration digest).
    pub fn grant(
        &self,
        records: &[WorkspaceHookTrustRecord],
    ) -> Result<WorkspaceHookTrustStoreFile, StorageError> {
        let schema = workspace_hook_trust_record_schema();
        let validated: Vec<WorkspaceHookTrustRecord> = records
            .iter()
            .map(|record| {
                let value =
                    serde_json::to_value(record).map_err(|error| StorageError::json(&error))?;
                let parsed = schema.parse(&value).map_err(schema_error)?;
                serde_json::from_value(parsed).map_err(|error| StorageError::json(&error))
            })
            .collect::<Result<_, _>>()?;
        self.mutate(|current| {
            let mut order: Vec<String> = Vec::new();
            let mut next: HashMap<String, WorkspaceHookTrustRecord> = HashMap::new();
            for record in current.records.into_iter().chain(validated.iter().cloned()) {
                let key = record_key(&record);
                if !next.contains_key(&key) {
                    order.push(key.clone());
                }
                next.insert(key, record);
            }
            WorkspaceHookTrustStoreFile {
                schema_version: Default::default(),
                records: order
                    .into_iter()
                    .filter_map(|key| next.remove(&key))
                    .collect(),
            }
        })
    }

    /// Revokes a workspace's records (all of them, or the listed digests).
    pub fn revoke(
        &self,
        options: &WorkspaceHookTrustStoreRevokeOptions,
    ) -> Result<WorkspaceHookTrustStoreFile, StorageError> {
        if options
            .hook_declaration_digests
            .as_ref()
            .is_some_and(Vec::is_empty)
        {
            // An empty array would make an empty set and the filter would silently keep every
            // record; the caller could not tell "revoke all" (undefined) from "no target". The
            // three states are fixed: undefined revokes the whole workspace, a non-empty array
            // revokes exactly, an empty array is refused before any IO.
            return Err(StorageError::error(
                "hookDeclarationDigests must be undefined or non-empty",
            ));
        }
        let selected: Option<HashSet<&String>> = options
            .hook_declaration_digests
            .as_ref()
            .map(|digests| digests.iter().collect());
        self.mutate(|current| WorkspaceHookTrustStoreFile {
            schema_version: Default::default(),
            records: current
                .records
                .into_iter()
                .filter(|record| {
                    record.workspace_identity != options.workspace_identity
                        || selected.as_ref().is_some_and(|selected| {
                            !selected.contains(&record.hook_declaration_digest)
                        })
                })
                .collect(),
        })
    }

    /// Stamps `lastUsedAt` on the listed records.
    pub fn touch(
        &self,
        input: &WorkspaceHookTrustStoreTouchInput,
    ) -> Result<WorkspaceHookTrustStoreFile, StorageError> {
        let selected: HashSet<&String> = input.hook_declaration_digests.iter().collect();
        let used_at = input
            .used_at
            .clone()
            .unwrap_or_else(|| zc_json::date::to_iso((self.now)()));
        self.mutate(|current| WorkspaceHookTrustStoreFile {
            schema_version: Default::default(),
            records: current
                .records
                .into_iter()
                .map(|record| {
                    if record.workspace_identity == input.workspace_identity
                        && selected.contains(&record.hook_declaration_digest)
                    {
                        WorkspaceHookTrustRecord {
                            last_used_at: Some(used_at.clone()),
                            ..record
                        }
                    } else {
                        record
                    }
                })
                .collect(),
        })
    }

    /// Drops non-current records older than `maxAgeMs` and keeps at most `maxRecords`.
    pub fn compact(
        &self,
        options: &WorkspaceHookTrustStoreCompactOptions,
    ) -> Result<WorkspaceHookTrustStoreFile, StorageError> {
        if !options.max_age_ms.is_finite() || options.max_age_ms < 0.0 {
            return Err(StorageError::error(
                "maxAgeMs must be a nonnegative finite number",
            ));
        }
        if !zc_json::number::is_integer(options.max_records) || options.max_records < 1.0 {
            return Err(StorageError::error("maxRecords must be a positive integer"));
        }
        let now = options.now.unwrap_or_else(|| (self.now)());
        let current: HashSet<String> = options
            .current
            .iter()
            .map(|entry| trust_key(&entry.workspace_identity, &entry.hook_declaration_digest))
            .collect();
        self.mutate(|store| {
            let retained: Vec<WorkspaceHookTrustRecord> = store
                .records
                .into_iter()
                .filter(|record| {
                    if current.contains(&record_key(record)) {
                        return true;
                    }
                    record_timestamp(record)
                        .is_some_and(|timestamp| (now - timestamp) as f64 <= options.max_age_ms)
                })
                .collect();
            let (current_records, mut non_current): (Vec<_>, Vec<_>) = retained
                .into_iter()
                .partition(|record| current.contains(&record_key(record)));
            non_current.sort_by(|left, right| {
                match (record_timestamp(right), record_timestamp(left)) {
                    (Some(right), Some(left)) => right.cmp(&left),
                    _ => std::cmp::Ordering::Equal,
                }
            });
            let available = (options.max_records as usize).saturating_sub(current_records.len());
            WorkspaceHookTrustStoreFile {
                schema_version: Default::default(),
                records: current_records
                    .into_iter()
                    .chain(non_current.into_iter().take(available))
                    .collect(),
            }
        })
    }

    fn mutate(
        &self,
        update: impl FnOnce(WorkspaceHookTrustStoreFile) -> WorkspaceHookTrustStoreFile,
    ) -> Result<WorkspaceHookTrustStoreFile, StorageError> {
        self.enqueue(|| {
            self.ensure_security_directory()?;
            self.with_lock(|| {
                let loaded = self.read_current(true)?;
                let current = WorkspaceHookTrustStoreFile {
                    schema_version: Default::default(),
                    records: match loaded {
                        WorkspaceHookTrustStoreLoadResult::Ok { records } => records,
                        _ => Vec::new(),
                    },
                };
                let next = update(current);
                let value =
                    serde_json::to_value(&next).map_err(|error| StorageError::json(&error))?;
                let parsed = workspace_hook_trust_store_file_schema()
                    .parse(&value)
                    .map_err(schema_error)?;
                let next: WorkspaceHookTrustStoreFile =
                    serde_json::from_value(parsed).map_err(|error| StorageError::json(&error))?;
                self.atomic_write(&next)?;
                Ok(next)
            })
        })
    }

    fn enqueue<T>(
        &self,
        operation: impl FnOnce() -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        let _turn = self
            .mutation_queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        operation()
    }

    fn with_lock<T>(
        &self,
        operation: impl FnOnce() -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        let (handle, token) = self.acquire_lock()?;
        let outcome = operation();
        drop(handle);
        // Release only after verifying ownership: a stale recovery may have handed this
        // process's lock to a new holder, and an unconditional unlink would delete the new
        // holder's lock and let a later writer into the critical section concurrently.
        self.release_lock_if_owned(&token);
        outcome
    }

    fn acquire_lock(&self) -> Result<(File, String), StorageError> {
        let started_at = self.clock.wall_ms();
        loop {
            match create_exclusive(&self.lock_path) {
                Ok(mut handle) => {
                    // The lock holds pid + process start time + an unpredictable owner token. The
                    // start time identifies the process instance: a bare pid is reused, and a
                    // kill(pid, 0) liveness check alone would take a crashed owner's reused pid
                    // for a live owner and never reclaim the lock.
                    let token = zc_libs::ids::uuid_v4();
                    let mut owner = Map::new();
                    owner.insert("pid".into(), Value::from(own_pid()));
                    owner.insert(
                        "startTime".into(),
                        Value::from(current_process_start_time_ms(self.clock.as_ref())),
                    );
                    owner.insert("token".into(), Value::from(token.clone()));
                    let content =
                        format!("{}\n", zc_json::stringify::to_string(&Value::Object(owner)));
                    let written = match &self.write_lock_owner_metadata {
                        Some(write) => write(&mut handle, &content),
                        None => handle.write_all(content.as_bytes()),
                    };
                    if let Err(error) = written {
                        // open(wx) succeeded but the metadata write failed (disk full, ...): close
                        // the handle and delete the lock just created, or an empty lock would be
                        // reclaimed as ownerless and break mutual exclusion.
                        drop(handle);
                        let _ = std::fs::remove_file(&self.lock_path);
                        return Err(io_error(&error));
                    }
                    return Ok((handle, token));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    self.remove_stale_lock()?;
                    if self.clock.wall_ms() - started_at >= self.lock_timeout_ms {
                        return Err(StorageError::error(format!(
                            "Timed out acquiring Workspace Hook Trust store lock: {}",
                            self.lock_path.display()
                        )));
                    }
                    self.sleep(LOCK_RETRY_MS)?;
                }
                Err(error) => return Err(io_error(&error)),
            }
        }
    }

    /// Deletes the lock only while it still belongs to `token`.
    fn release_lock_if_owned(&self, token: &str) {
        let Some(owner) = self.read_lock_owner() else {
            return;
        };
        if owner.token != token {
            return;
        }
        let _ = std::fs::remove_file(&self.lock_path);
    }

    fn read_lock_owner(&self) -> Option<LockOwnerMetadata> {
        // An empty or broken lock of an old version has no owner.
        let text = std::fs::read_to_string(&self.lock_path).ok()?;
        let parsed: Value = serde_json::from_str(&text).ok()?;
        let pid = parsed.get("pid").and_then(Value::as_f64)?;
        let token = parsed.get("token").and_then(Value::as_str)?.to_string();
        Some(LockOwnerMetadata {
            pid: pid as i64,
            token,
            start_time: parsed
                .get("startTime")
                .and_then(Value::as_f64)
                .map(|time| time as i64),
        })
    }

    /// Liveness of a pid (signal 0 in the TypeScript).
    fn is_process_alive(&self, pid: i64) -> bool {
        pid == own_pid() || Path::new(&format!("/proc/{pid}")).exists()
    }

    fn remove_stale_lock(&self) -> Result<(), StorageError> {
        let metadata = match std::fs::metadata(&self.lock_path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(io_error(&error)),
        };
        let mtime_ms = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0.0, |duration| duration.as_secs_f64() * 1000.0);
        if self.clock.wall_ms() as f64 - mtime_ms <= self.stale_lock_ms as f64 {
            return Ok(());
        }
        // Old but the holder is alive (sleeping, paused in a debugger, slowed by a virus
        // scanner): not reclaimed; mtime cannot tell "dead" from "slow", a liveness check can. A
        // lock without a parseable owner (an old empty file) has no pid and is reclaimed.
        let remove = || match std::fs::remove_file(&self.lock_path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(io_error(&error)),
            _ => Ok(()),
        };
        let Some(owner) = self.read_lock_owner() else {
            return remove();
        };
        if owner.pid == own_pid() {
            return Ok(());
        }
        if !self.is_process_alive(owner.pid) {
            return remove();
        }
        // A live pid is not a live owner: compare the instance start times. Equal -> the owner
        // is alive (keep); different -> the pid changed hands (reclaim). An unavailable probe or
        // a lock without startTime (the previous format) counts as alive.
        let current_start = match &self.probe_process_start_time {
            Some(probe) => probe(owner.pid),
            None => probe_process_start_time_default(owner.pid, self.clock.as_ref()),
        };
        let (Some(current_start), Some(start_time)) = (current_start, owner.start_time) else {
            return Ok(());
        };
        if (current_start - start_time).abs() > LOCK_START_TIME_TOLERANCE_MS {
            return remove();
        }
        Ok(())
    }

    fn ensure_security_directory(&self) -> Result<(), StorageError> {
        let directory = self.file_path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(directory).map_err(|error| io_error(&error))?;
        set_mode(directory, 0o700).map_err(|error| io_error(&error))
    }

    fn read_current(
        &self,
        recover_corrupt: bool,
    ) -> Result<WorkspaceHookTrustStoreLoadResult, StorageError> {
        let content = match std::fs::read(&self.file_path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(WorkspaceHookTrustStoreLoadResult::Missing {
                    records: Vec::new(),
                });
            }
            Err(error) => return Err(io_error(&error)),
        };

        let parsed = serde_json::from_str::<Value>(&content)
            .map_err(|error| StorageError::json(&error))
            .and_then(|value| {
                workspace_hook_trust_store_file_schema()
                    .parse(&value)
                    .map_err(schema_error)
            })
            .and_then(|value| {
                serde_json::from_value::<WorkspaceHookTrustStoreFile>(value)
                    .map_err(|error| StorageError::json(&error))
            });
        match parsed {
            Ok(file) => {
                // chmod hardens permissions as a side effect; a read-only directory or odd
                // ownership must not fail the whole load, the next mutate tries again.
                let _ = set_mode(&self.file_path, 0o600);
                Ok(WorkspaceHookTrustStoreLoadResult::Ok {
                    records: file.records,
                })
            }
            Err(error) => {
                if !recover_corrupt {
                    return Err(error);
                }
                let recovered_corrupt_path = format!(
                    "{}.corrupt-{}",
                    self.file_path.to_string_lossy(),
                    (self.now)()
                );
                // A failed rename (read-only directory, ...) still returns the corrupt state:
                // corrupt means nothing is trusted (fail closed), and the file left in place is
                // judged corrupt again on the next load.
                if std::fs::rename(&self.file_path, &recovered_corrupt_path).is_ok() {
                    let _ = set_mode(Path::new(&recovered_corrupt_path), 0o600);
                }
                Ok(WorkspaceHookTrustStoreLoadResult::Corrupt {
                    records: Vec::new(),
                    recovered_corrupt_path,
                })
            }
        }
    }

    fn atomic_write(&self, store: &WorkspaceHookTrustStoreFile) -> Result<(), StorageError> {
        let directory = self.file_path.parent().unwrap_or_else(|| Path::new("."));
        let base_name = self
            .file_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let temp_path = directory.join(format!(
            ".{base_name}.{}.{}.{}.tmp",
            own_pid(),
            self.clock.wall_ms(),
            zc_libs::ids::random_hex(7)
        ));
        let value = serde_json::to_value(store).map_err(|error| StorageError::json(&error))?;
        let written = (|| -> Result<(), StorageError> {
            let mut handle = create_exclusive(&temp_path).map_err(|error| io_error(&error))?;
            handle
                .write_all(
                    format!("{}\n", zc_json::stringify::to_string_pretty(&value, 2)).as_bytes(),
                )
                .map_err(|error| io_error(&error))?;
            handle.sync_all().map_err(|error| io_error(&error))?;
            drop(handle);
            if let Some(before_rename) = &self.before_rename {
                before_rename()?;
            }
            self.rename_with_retry(&temp_path)?;
            set_mode(&self.file_path, 0o600).map_err(|error| io_error(&error))
        })();
        if let Err(error) = written {
            let _ = std::fs::remove_file(&temp_path);
            return Err(error);
        }
        Ok(())
    }

    fn rename_with_retry(&self, temp_path: &Path) -> Result<(), StorageError> {
        let mut attempt = 0;
        loop {
            let renamed = match &self.rename_file {
                Some(rename) => rename(temp_path, &self.file_path),
                None => std::fs::rename(temp_path, &self.file_path),
            };
            match renamed {
                Ok(()) => return Ok(()),
                Err(error) => {
                    let Some(delay_ms) = self.rename_retry_delays_ms.get(attempt).copied() else {
                        return Err(io_error(&error));
                    };
                    if !is_retryable_rename_error(&error) {
                        return Err(io_error(&error));
                    }
                    // Windows virus scanners / indexers may hold the target briefly; a single
                    // rename would report an fsynced trust mutation as failed. Only known
                    // transient codes get a bounded retry.
                    self.sleep(delay_ms)?;
                    attempt += 1;
                }
            }
        }
    }
}

fn is_retryable_rename_error(error: &io::Error) -> bool {
    matches!(
        zc_libs::fsx::io_error_code(error),
        Some("EPERM" | "EBUSY" | "EACCES")
    )
}

fn read_user_config(path: &Path) -> Result<Map<String, Value>, StorageError> {
    let text = match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(_) => {
            return Err(StorageError::error(format!(
                "Unable to read trusted user config for Workspace Hook Trust store: {}",
                path.display()
            )));
        }
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(config)) => Ok(config),
        Ok(_) => Ok(Map::new()),
        Err(_) => Err(StorageError::error(format!(
            "Unable to read trusted user config for Workspace Hook Trust store: {}",
            path.display()
        ))),
    }
}

fn resolve_trusted_user_path(path: &str, home: &Path) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        return home.join(rest);
    }
    if Path::new(path).is_absolute() {
        return resolve_path(None, Path::new(path));
    }
    // Security: a relative storage.dir of the user config is bound to the home directory and
    // must not drift with the workspace cwd.
    resolve_path(Some(home), Path::new(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("test executable");
        let dir = exe
            .parent()
            .expect("directory")
            .join(format!("a1-scratch-{}", std::process::id()))
            .join(name);
        std::fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    /// A 64-character hex digest whose last character is `tag`.
    fn digest(tag: &str) -> String {
        format!("{}{tag}", "0".repeat(64 - tag.len()))
    }

    fn record(workspace: &str, tag: &str, granted_at: &str) -> WorkspaceHookTrustRecord {
        let digest = digest(tag);
        serde_json::from_value(serde_json::json!({
            "workspaceIdentity": workspace, "hookDeclarationDigest": digest, "digestAlgorithm": "sha256",
            "decision": "trusted", "grantedAt": granted_at, "eventAtGrant": "PreToolUse",
            "displayCommandAtGrant": "echo", "sourcePathAtGrant": ".zcode/settings.json"
        }))
        .expect("a valid trust record")
    }

    #[test]
    fn grant_revoke_touch_compact_and_corruption() {
        let dir = scratch("trust");
        let path = dir.join("security").join(TRUST_STORE_FILE);
        let store = create_file_workspace_hook_trust_store(FileWorkspaceHookTrustStoreOptions {
            file_path: path.to_string_lossy().into_owned(),
            now: Some(Box::new(|| 1_795_000_000_000)),
            ..Default::default()
        });
        assert!(matches!(
            store.load().expect("load"),
            WorkspaceHookTrustStoreLoadResult::Missing { .. }
        ));
        let granted = store
            .grant(&[
                record("ws", "1", "2026-11-01T00:00:00.000Z"),
                record("ws", "2", "2026-01-01T00:00:00.000Z"),
            ])
            .expect("grant");
        assert_eq!(granted.records.len(), 2);
        assert!(
            !dir.join("security")
                .join(format!("{TRUST_STORE_FILE}.lock"))
                .exists(),
            "lock released"
        );
        let text = std::fs::read_to_string(&path).expect("file");
        assert!(
            text.starts_with("{\n  \"schemaVersion\": 1,\n  \"records\": [")
                && text.ends_with("}\n"),
            "{text}"
        );
        let touched = store
            .touch(&WorkspaceHookTrustStoreTouchInput {
                workspace_identity: "ws".into(),
                hook_declaration_digests: vec![digest("1")],
                used_at: None,
            })
            .expect("touch");
        // `new Date(1795000000000).toISOString()` (lanes/a1/pin_values.ts).
        assert_eq!(
            touched.records[0].last_used_at.as_deref(),
            Some("2026-11-18T11:06:40.000Z")
        );
        let compacted = store
            .compact(&WorkspaceHookTrustStoreCompactOptions {
                current: vec![],
                max_age_ms: 30.0 * 86_400_000.0,
                max_records: 10.0,
                now: None,
            })
            .expect("compact");
        assert_eq!(
            compacted
                .records
                .iter()
                .map(|r| r.hook_declaration_digest.clone())
                .collect::<Vec<_>>(),
            vec![digest("1")]
        );
        assert!(
            store
                .compact(&WorkspaceHookTrustStoreCompactOptions {
                    current: vec![],
                    max_age_ms: -1.0,
                    max_records: 1.0,
                    now: None
                })
                .is_err()
        );
        let error = store
            .revoke(&WorkspaceHookTrustStoreRevokeOptions {
                workspace_identity: "ws".into(),
                hook_declaration_digests: Some(vec![]),
            })
            .expect_err("empty digests");
        assert_eq!(
            error.message(),
            "hookDeclarationDigests must be undefined or non-empty"
        );
        let revoked = store
            .revoke(&WorkspaceHookTrustStoreRevokeOptions {
                workspace_identity: "ws".into(),
                hook_declaration_digests: None,
            })
            .expect("revoke");
        assert!(revoked.records.is_empty());
        std::fs::write(&path, "{not json").expect("corrupt the file");
        match store.load().expect("load") {
            WorkspaceHookTrustStoreLoadResult::Corrupt {
                recovered_corrupt_path,
                ..
            } => {
                assert!(recovered_corrupt_path.ends_with(".corrupt-1795000000000"));
                assert!(Path::new(&recovered_corrupt_path).exists());
            }
            other => panic!("expected corrupt, got {other:?}"),
        }
    }

    #[test]
    fn a_live_lock_times_out_and_a_stale_ownerless_lock_is_reclaimed() {
        let dir = scratch("trust-lock");
        let path = dir.join("security").join(TRUST_STORE_FILE);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        let lock = PathBuf::from(format!("{}.lock", path.to_string_lossy()));
        std::fs::write(
            &lock,
            format!("{{\"pid\":{},\"token\":\"other\"}}\n", std::process::id()),
        )
        .expect("lock");
        let store = FileWorkspaceHookTrustStore::new(FileWorkspaceHookTrustStoreOptions {
            file_path: path.to_string_lossy().into_owned(),
            lock_timeout_ms: Some(50),
            ..Default::default()
        });
        let error = store.load().expect_err("held by this process");
        assert!(
            error
                .message()
                .starts_with("Timed out acquiring Workspace Hook Trust store lock: "),
            "{}",
            error.message()
        );
        assert!(lock.exists(), "a lock of another owner is never deleted");
        std::fs::write(&lock, "").expect("ownerless lock");
        let reclaiming = FileWorkspaceHookTrustStore::new(FileWorkspaceHookTrustStoreOptions {
            file_path: path.to_string_lossy().into_owned(),
            stale_lock_ms: Some(-1),
            ..Default::default()
        });
        assert!(matches!(
            reclaiming.load().expect("reclaimed"),
            WorkspaceHookTrustStoreLoadResult::Missing { .. }
        ));
    }

    #[test]
    fn storage_dir_of_the_user_config_moves_the_store() {
        let dir = scratch("trust-path");
        let config = dir.join("config.json");
        std::fs::write(&config, r#"{"storage":{"dir":" ~/data "}}"#).expect("config");
        let path = resolve_workspace_hook_trust_store_path(&WorkspaceHookTrustStorePathOptions {
            home_dir: Some(dir.to_string_lossy().into_owned()),
            user_config_path: Some(config.to_string_lossy().into_owned()),
        })
        .expect("path");
        assert_eq!(
            path,
            dir.join("data")
                .join("security")
                .join(TRUST_STORE_FILE)
                .to_string_lossy()
        );
        std::fs::write(&config, "[]").expect("config");
        let default =
            resolve_workspace_hook_trust_store_path(&WorkspaceHookTrustStorePathOptions {
                home_dir: Some(dir.to_string_lossy().into_owned()),
                user_config_path: Some(config.to_string_lossy().into_owned()),
            })
            .expect("path");
        assert!(default.ends_with("/.polybius/security/workspace-hook-trust-v1.json"));
    }
}
