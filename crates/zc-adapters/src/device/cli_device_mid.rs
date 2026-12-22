//! Port of `apps/zcode-cli/packages/adapters/src/device/cli-device-mid.ts`: the device id
//! (`deviceMid`) of the CLI host, kept in `<base>/.polybius/v2/telemetry-state.json` (the file
//! and field the desktop app shares).
//!
//! Differences from the TypeScript:
//! - The per-state-file promise cache is a process-wide map of results; the first caller of a
//!   file computes the id while holding the map, later callers get the same id.
//! - `process.kill(pid, 0)` is the existence of `/proc/<pid>` (no `unsafe` outside the
//!   foundation crates; see lanes/a1/REQUESTS.md).
//! - Waits sleep on the system clock; the environment is read only when `env` is absent.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Map, Value};
use zc_rt::{CancelToken, Clock, SystemClock};

const LOCK_RETRY_DELAY_MS: u64 = 10;
const LOCK_RETRY_COUNT: usize = 200;
const LOCK_STALE_MS: f64 = 5.0 * 60.0 * 1000.0;
const ZCODE_DATA_BASE_DIR_ENV_KEY: &str = "ZCODE_DATA_BASE_DIR";

/// The owner of the state lock file.
struct TelemetryLockOwner {
    pid: i64,
}

/// The options of [`ensure_cli_device_mid`].
#[derive(Clone, Default)]
pub struct EnsureCliDeviceMidOptions {
    pub base_dir: Option<String>,
    pub create_id: Option<Arc<dyn Fn() -> String + Send + Sync>>,
    pub env: Option<HashMap<String, String>>,
}

impl std::fmt::Debug for EnsureCliDeviceMidOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnsureCliDeviceMidOptions")
            .field("base_dir", &self.base_dir)
            .finish_non_exhaustive()
    }
}

fn device_mid_cache_by_state_file() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Ensures a deviceMid exists on the CLI host; it is the device identity of feedback and provider
/// request headers, shared with the desktop app. File system failures never block a model
/// request: the process keeps using the fallback UUID it generated first.
pub fn ensure_cli_device_mid(options: &EnsureCliDeviceMidOptions) -> String {
    let state_file = resolve_cli_telemetry_state_file(options);
    let mut cache = device_mid_cache_by_state_file()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(cached) = cache.get(&state_file) {
        return cached.clone();
    }

    let create_id: Arc<dyn Fn() -> String + Send + Sync> = options
        .create_id
        .clone()
        .unwrap_or_else(|| Arc::new(zc_shared::uuid::create_uuid));
    let generated: OnceLock<String> = OnceLock::new();
    let get_generated_device_mid = || generated.get_or_init(|| create_id()).clone();
    let device_mid = ensure_persisted_device_mid(&get_generated_device_mid, Path::new(&state_file))
        .unwrap_or_else(|_| get_generated_device_mid());
    cache.insert(state_file, device_mid.clone());
    device_mid
}

fn home_dir() -> PathBuf {
    zc_libs::fsx::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

fn resolve_cli_telemetry_state_file(options: &EnsureCliDeviceMidOptions) -> String {
    let configured = match &options.base_dir {
        Some(base_dir) => base_dir.clone(),
        None => {
            let value = match &options.env {
                Some(env) => env.get(ZCODE_DATA_BASE_DIR_ENV_KEY).cloned(),
                None => std::env::var(ZCODE_DATA_BASE_DIR_ENV_KEY).ok(),
            };
            match value {
                Some(value) => value
                    .trim_matches(zc_json::number::is_js_whitespace)
                    .to_string(),
                None => home_dir().to_string_lossy().into_owned(),
            }
        }
    };
    let base_dir = if configured.is_empty() {
        home_dir().to_string_lossy().into_owned()
    } else {
        configured
    };
    resolve_user_path(&base_dir)
        .join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
        .join("v2")
        .join("telemetry-state.json")
        .to_string_lossy()
        .into_owned()
}

fn ensure_persisted_device_mid(
    get_generated_device_mid: &dyn Fn() -> String,
    state_file: &Path,
) -> std::io::Result<String> {
    if let Some(existing) = read_device_mid(&read_telemetry_state(state_file)) {
        return Ok(existing);
    }
    with_telemetry_state_lock(state_file, |mut state| {
        if let Some(locked_existing) = read_device_mid(&state) {
            return Ok(locked_existing);
        }
        let device_mid = get_generated_device_mid();
        state.insert("deviceMid".to_string(), Value::from(device_mid.clone()));
        write_telemetry_state(state_file, &state)?;
        Ok(device_mid)
    })
}

fn read_device_mid(state: &Map<String, Value>) -> Option<String> {
    state
        .get("deviceMid")
        .and_then(Value::as_str)
        .filter(|mid| !mid.is_empty())
        .map(str::to_string)
}

fn read_telemetry_state(state_file: &Path) -> Map<String, Value> {
    match std::fs::read(state_file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
    {
        Some(Value::Object(state)) => state,
        _ => Map::new(),
    }
}

fn write_telemetry_state(state_file: &Path, state: &Map<String, Value>) -> std::io::Result<()> {
    let directory = state_file.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(directory)?;
    let base_name = state_file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp_file = directory.join(format!(
        ".{base_name}.{}.{}.{}.tmp",
        std::process::id(),
        SystemClock::new().wall_ms(),
        zc_libs::ids::random_hex(7)
    ));
    let written = std::fs::write(
        &temp_file,
        zc_json::stringify::to_string_pretty(&Value::Object(state.clone()), 2),
    )
    .and_then(|()| std::fs::rename(&temp_file, state_file));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp_file);
    }
    written
}

fn with_telemetry_state_lock<T>(
    state_file: &Path,
    run: impl Fn(Map<String, Value>) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let directory = state_file.parent().unwrap_or_else(|| Path::new("."));
    let lock_file = directory.join("telemetry-state.lock");
    std::fs::create_dir_all(directory)?;
    let clock = SystemClock::new();

    for _ in 0..LOCK_RETRY_COUNT {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_file)
        {
            Ok(mut handle) => {
                let mut owner = Map::new();
                owner.insert("createdAt".into(), Value::from(clock.wall_ms()));
                owner.insert("pid".into(), Value::from(std::process::id()));
                let outcome = handle
                    .write_all(zc_json::stringify::to_string(&Value::Object(owner)).as_bytes())
                    .and_then(|()| run(read_telemetry_state(state_file)));
                drop(handle);
                let _ = std::fs::remove_file(&lock_file);
                return outcome;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if remove_stale_telemetry_lock_if_needed(&lock_file, clock.wall_ms()) {
                    continue;
                }
                // A failed sleep (never cancelled here) only shortens the wait.
                let _ = clock.sleep(
                    Duration::from_millis(LOCK_RETRY_DELAY_MS),
                    &CancelToken::new(),
                );
            }
            Err(error) => return Err(error),
        }
    }

    Err(std::io::Error::other("CLI telemetry state lock timeout"))
}

fn remove_stale_telemetry_lock_if_needed(lock_file: &Path, timestamp: i64) -> bool {
    let Ok(metadata) = std::fs::metadata(lock_file) else {
        return false;
    };
    let mtime_ms = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0.0, |duration| duration.as_secs_f64() * 1000.0);
    if (timestamp as f64) - mtime_ms < LOCK_STALE_MS {
        match read_telemetry_lock_owner(lock_file) {
            None => return false,
            Some(owner) if is_process_alive(owner.pid) => return false,
            Some(_) => {}
        }
    }
    let _ = std::fs::remove_file(lock_file);
    true
}

fn read_telemetry_lock_owner(lock_file: &Path) -> Option<TelemetryLockOwner> {
    let parsed: Value = serde_json::from_slice(&std::fs::read(lock_file).ok()?).ok()?;
    let pid = parsed.get("pid").and_then(Value::as_f64)?;
    parsed.get("createdAt").and_then(Value::as_f64)?;
    Some(TelemetryLockOwner { pid: pid as i64 })
}

fn is_process_alive(pid: i64) -> bool {
    if pid <= 0 {
        return false;
    }
    Path::new(&format!("/proc/{pid}")).exists()
}

/// `~`, `~/...` and `path.resolve` of anything else.
fn resolve_user_path(value: &str) -> PathBuf {
    if value == "~" {
        return home_dir();
    }
    if let Some(rest) = value.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    let absolute = std::path::absolute(value).unwrap_or_else(|_| PathBuf::from(value));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_mid_is_created_once_and_kept() {
        let exe = std::env::current_exe().expect("test executable");
        let base = exe
            .parent()
            .expect("directory")
            .join(format!("a1-scratch-{}", std::process::id()))
            .join("device");
        let options = EnsureCliDeviceMidOptions {
            base_dir: Some(base.to_string_lossy().into_owned()),
            create_id: Some(Arc::new(|| "mid-1".to_string())),
            env: Some(HashMap::new()),
        };
        assert_eq!(ensure_cli_device_mid(&options), "mid-1");
        let state = base
            .join(".polybius")
            .join("v2")
            .join("telemetry-state.json");
        assert_eq!(
            std::fs::read_to_string(&state).expect("state file"),
            "{\n  \"deviceMid\": \"mid-1\"\n}"
        );
        assert!(
            !state.with_file_name("telemetry-state.lock").exists(),
            "lock released"
        );
        let again = EnsureCliDeviceMidOptions {
            create_id: Some(Arc::new(|| "mid-2".to_string())),
            ..options
        };
        assert_eq!(ensure_cli_device_mid(&again), "mid-1");
        assert_eq!(
            read_device_mid(&read_telemetry_state(&state)).as_deref(),
            Some("mid-1")
        );
    }
}
