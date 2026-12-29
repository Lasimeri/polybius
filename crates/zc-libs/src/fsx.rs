//! File-system helpers: atomic writes, inter-process file locks, home directory and tilde
//! expansion.
//!
//! Ports `packages/services/src/fs/atomicFileUtils.ts` (`atomicWriteText`, `withAtomicFileLock`),
//! the lock protocol of `packages/shared/src/node/atomicFileLock.ts` (`acquireFileLock`,
//! `lockInstanceObserver.ts`) and the file helpers of `privateFilePersistence.ts`
//! (`withFileLock`, `atomicWritePrivateTextFile`).
//!
//! The lock-file protocol is kept byte for byte so that ZCode processes written in either
//! language exclude each other:
//!
//! * the lock of `<file>` is the directory `<file>.lock`, created with a plain `mkdir`;
//! * its single owner is the file `owner-<token>.json` holding
//!   `{"pid":N,"createdAt":MS,"token":"..."}` and a newline;
//! * after writing its owner file the creator re-reads the directory and gives up unless the
//!   directory identity (device and inode) is unchanged and its owner file is the only one;
//! * a waiter reclaims a lock whose owner process is gone, or whose owner record carries no
//!   usable pid and is older than the ownerless grace; a lock left as a single file by older
//!   versions is handled too.
//!
//! Differences from the TypeScript: waiting is cancellable (`CancelToken`), the lock wait uses a
//! monotonic clock, rename retries on `EPERM`/`EBUSY`/`EACCES` are only on by default on Windows
//! (on Linux and macOS these codes are real permission errors and retrying them would only delay
//! the failure by six seconds), the sweep of old temporary files takes only names of a form that a
//! writer makes ([`cleanup_stale_temp_files`] lists the three), and the `beforeRename`/`runRename`
//! hooks and the fault injection of the TypeScript are not here: they are in
//! crates/zc-services/src/fs/atomic_file_utils.rs, the port of `atomicFileUtils.ts` for the
//! services, which calls the lock and the sweep of this file. [`FileLock::acquire_with_clock`]
//! waits on a clock that is handed in; [`FileLock::acquire_with`] is the same on the system's.

use std::collections::{HashMap, VecDeque};
use std::ffi::{CStr, OsStr, OsString};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zc_rt::{CancelReason, CancelToken, Clock, RtError, SystemClock};

use crate::ids;

/// The `code` of the error that a timed-out lock wait raises
/// (`ZCODE_FILE_LOCK_TIMEOUT_ERROR_CODE`).
pub const FILE_LOCK_TIMEOUT_ERROR_CODE: &str = "ZCODE_FILE_LOCK_TIMEOUT";

/// Default pauses between lock attempts, in milliseconds (the last one repeats).
pub const DEFAULT_LOCK_RETRY_DELAYS_MS: [u64; 5] = [25, 50, 100, 200, 400];
/// Default age after which a lock without a usable owner pid counts as abandoned.
pub const DEFAULT_LOCK_OWNERLESS_GRACE_MS: u64 = 100;
/// Default total time a lock wait may take.
pub const DEFAULT_LOCK_MAX_WAIT_MS: u64 = 8_000;
/// Default age after which a leftover `*.tmp` file of an atomic write is deleted.
pub const DEFAULT_TEMP_FILE_STALE_MS: u64 = 60_000;
/// Rename retry delays of `atomicWriteText` (Windows only by default, see the module doc).
pub const DEFAULT_RENAME_RETRY_DELAYS_MS: [u64; 7] = [50, 100, 200, 400, 800, 1600, 3200];

/// A lock owner record may claim to be created at most this far in the future.
const MAX_LOCK_METADATA_CLOCK_SKEW_MS: f64 = 5.0 * 60_000.0;

/// What can go wrong in this module.
#[derive(Debug)]
pub enum FsxError {
    /// The cancel token fired (never reported as a failure).
    Cancelled(CancelReason),
    /// An operating-system error.
    Io(io::Error),
    /// An operating-system error of a known call on a known path, with node's text for it:
    /// `EACCES: permission denied, mkdir '<path>'`.
    System {
        /// The error of the system; its code is node's `error.code`.
        error: io::Error,
        /// The system call that failed, by node's name for it.
        syscall: &'static str,
        /// The path the call was made on.
        path: PathBuf,
    },
    /// The lock could not be taken within the allowed time.
    LockTimeout {
        /// The file the lock protects.
        path: PathBuf,
        /// The lock directory that stayed held.
        lock_file: PathBuf,
        /// How long the wait lasted.
        waited_ms: u64,
    },
}

impl FsxError {
    /// True for `Cancelled`.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, FsxError::Cancelled(_))
    }

    /// The Node-style error code: `ZCODE_FILE_LOCK_TIMEOUT` for a lock timeout, otherwise the
    /// errno name (`ENOENT`, `EEXIST`, ...) when known.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            FsxError::Cancelled(_) => None,
            FsxError::Io(err) => io_error_code(err),
            FsxError::System { error, .. } => io_error_code(error),
            FsxError::LockTimeout { .. } => Some(FILE_LOCK_TIMEOUT_ERROR_CODE),
        }
    }
}

impl fmt::Display for FsxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FsxError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            FsxError::Io(err) => write!(f, "{err}"),
            FsxError::System {
                error,
                syscall,
                path,
            } => {
                match io_error_code(error) {
                    Some(code) => write!(f, "{code}: {}", io_error_description(code))?,
                    None => write!(f, "{error}")?,
                }
                write!(f, ", {syscall} '{}'", path.display())
            }
            FsxError::LockTimeout {
                lock_file,
                waited_ms,
                ..
            } => write!(
                f,
                "Timed out after {waited_ms}ms waiting for the ZCode file lock: {}",
                lock_file.display()
            ),
        }
    }
}

impl std::error::Error for FsxError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FsxError::Io(err) => Some(err),
            FsxError::System { error, .. } => Some(error),
            FsxError::Cancelled(_) | FsxError::LockTimeout { .. } => None,
        }
    }
}

impl From<io::Error> for FsxError {
    fn from(err: io::Error) -> Self {
        FsxError::Io(err)
    }
}

impl From<RtError> for FsxError {
    fn from(err: RtError) -> Self {
        match err {
            RtError::Cancelled(reason) => FsxError::Cancelled(reason),
            RtError::Io(err) => FsxError::Io(err),
            RtError::Closed => FsxError::Io(io::Error::from(io::ErrorKind::BrokenPipe)),
            RtError::Other(text) => FsxError::Io(io::Error::other(text)),
        }
    }
}

impl From<FsxError> for io::Error {
    fn from(err: FsxError) -> Self {
        match err {
            FsxError::Io(err) => err,
            FsxError::System { error, .. } => error,
            FsxError::Cancelled(reason) => {
                io::Error::new(io::ErrorKind::Interrupted, format!("cancelled: {reason}"))
            }
            timeout @ FsxError::LockTimeout { .. } => {
                io::Error::new(io::ErrorKind::TimedOut, timeout.to_string())
            }
        }
    }
}

/// The Node `err.code` name of an I/O error, for the codes ZCodium looks at.
pub fn io_error_code(err: &io::Error) -> Option<&'static str> {
    let name = match err.raw_os_error()? {
        libc::ENOENT => "ENOENT",
        libc::EEXIST => "EEXIST",
        libc::EACCES => "EACCES",
        libc::EPERM => "EPERM",
        libc::EBUSY => "EBUSY",
        libc::ENOTEMPTY => "ENOTEMPTY",
        libc::ENOTDIR => "ENOTDIR",
        libc::EISDIR => "EISDIR",
        libc::ESRCH => "ESRCH",
        libc::EXDEV => "EXDEV",
        libc::EINVAL => "EINVAL",
        libc::ENOSPC => "ENOSPC",
        libc::EROFS => "EROFS",
        libc::ELOOP => "ELOOP",
        _ => return None,
    };
    Some(name)
}

/// libuv's text of an error code, as node prints it after the code.
pub fn io_error_description(code: &str) -> &'static str {
    match code {
        "ELOOP" => "too many symbolic links encountered",
        "ENOENT" => "no such file or directory",
        "EACCES" => "permission denied",
        "EEXIST" => "file already exists",
        "ENOTDIR" => "not a directory",
        "EISDIR" => "illegal operation on a directory",
        "ENOTEMPTY" => "directory not empty",
        "ENOSPC" => "no space left on device",
        "EPERM" => "operation not permitted",
        "EBUSY" => "resource busy or locked",
        "EXDEV" => "cross-device link not permitted",
        "EROFS" => "read-only file system",
        "EINVAL" => "invalid argument",
        "EADDRINUSE" => "address already in use",
        _ => "unknown error",
    }
}

fn has_errno(err: &io::Error, errno: i32) -> bool {
    err.raw_os_error() == Some(errno)
}

fn relock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---------------------------------------------------------------------------------------------
// Home directory, tilde expansion, optional reads
// ---------------------------------------------------------------------------------------------

/// The user's home directory like `os.homedir()`: `$HOME` when set and non-empty, otherwise the
/// password-database entry of the effective user.
pub fn home_dir() -> Option<PathBuf> {
    match std::env::var_os("HOME") {
        Some(home) if !home.is_empty() => Some(PathBuf::from(home)),
        _ => passwd_home_dir(),
    }
}

fn passwd_home_dir() -> Option<PathBuf> {
    // SAFETY: `passwd` is a plain C struct of integers and pointers, for which the all-zero bit
    // pattern is a valid value; getpwuid_r overwrites it before it is read.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buffer = vec![0u8; 1024];
    loop {
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: `entry` and `buffer` outlive the call; the buffer length passed is its real
        // length; `found` receives either null or a pointer to `entry`. geteuid has no
        // preconditions.
        let status = unsafe {
            libc::getpwuid_r(
                libc::geteuid(),
                &mut entry,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut found,
            )
        };
        if status == libc::ERANGE && buffer.len() < (1 << 20) {
            buffer.resize(buffer.len() * 2, 0);
            continue;
        }
        if status != 0 || found.is_null() || entry.pw_dir.is_null() {
            return None;
        }
        // SAFETY: getpwuid_r succeeded, so `pw_dir` points to a NUL-terminated string inside
        // `buffer`, which is still alive here; the bytes are copied before `buffer` is dropped.
        let dir = unsafe { CStr::from_ptr(entry.pw_dir) };
        let bytes = dir.to_bytes();
        if bytes.is_empty() {
            return None;
        }
        return Some(PathBuf::from(OsString::from_vec(bytes.to_vec())));
    }
}

/// Expands a leading `~` (alone, or followed by `/` or `\`) to the home directory, like the
/// `startsWith("~/")` helpers of ZCodium. Anything else, and every path when the home directory
/// is unknown, is returned unchanged. No lexical normalisation is done.
pub fn expand_tilde(path: &str) -> PathBuf {
    let Some(home) = home_dir() else {
        return PathBuf::from(path);
    };
    if path == "~" {
        return home;
    }
    match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        Some(rest) => home.join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(path),
    }
}

/// Reads a file as bytes; a missing file (`ENOENT`) is `Ok(None)`, every other error is returned.
pub fn read_if_exists(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// Reads a file as UTF-8 text (invalid sequences become U+FFFD, like `readFile(path, "utf8")`);
/// a missing file is `Ok(None)`.
pub fn read_to_string_if_exists(path: &Path) -> io::Result<Option<String>> {
    Ok(read_if_exists(path)?.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
}

fn now_ms_f64() -> f64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs_f64() * 1000.0,
        Err(_) => 0.0,
    }
}

fn now_ms_u64() -> u64 {
    now_ms_f64() as u64
}

fn mtime_ms(meta: &fs::Metadata) -> f64 {
    meta.mtime() as f64 * 1000.0 + meta.mtime_nsec() as f64 / 1_000_000.0
}

fn birthtime_ms(meta: &fs::Metadata) -> f64 {
    match meta.created().map(|time| time.duration_since(UNIX_EPOCH)) {
        Ok(Ok(elapsed)) => elapsed.as_secs_f64() * 1000.0,
        _ => -1.0,
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut text: OsString = path.as_os_str().to_os_string();
    text.push(suffix);
    PathBuf::from(text)
}

/// Waits `millis` of real time, returning early with `Cancelled` when the token fires.
fn sleep_cancellable(cancel: &CancelToken, millis: u64) -> Result<(), FsxError> {
    if millis > 0 {
        cancel.wait(Duration::from_millis(millis));
    }
    cancel.check().map_err(FsxError::from)
}

// ---------------------------------------------------------------------------------------------
// File locks
// ---------------------------------------------------------------------------------------------

/// Tuning of a lock wait (the three numbers `acquireFileLock` takes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLockOptions {
    /// Pauses between attempts in milliseconds; the last entry repeats. Empty means one attempt.
    pub retry_delays_ms: Vec<u64>,
    /// Age after which a lock without a usable owner pid is reclaimed (capped at half of
    /// `max_wait_ms`).
    pub ownerless_grace_ms: u64,
    /// Total time to wait.
    pub max_wait_ms: u64,
}

impl Default for FileLockOptions {
    fn default() -> Self {
        FileLockOptions {
            retry_delays_ms: DEFAULT_LOCK_RETRY_DELAYS_MS.to_vec(),
            ownerless_grace_ms: DEFAULT_LOCK_OWNERLESS_GRACE_MS,
            max_wait_ms: DEFAULT_LOCK_MAX_WAIT_MS,
        }
    }
}

/// A held inter-process lock on a file path. Dropping it (or [`FileLock::release`]) removes the
/// owner record and the lock directory; both steps ignore errors.
#[derive(Debug)]
pub struct FileLock {
    lock_file: PathBuf,
    owner_file: PathBuf,
    released: bool,
}

struct OwnerMetadata {
    created_at: Option<f64>,
    pid: Option<i64>,
}

/// Remembers when a lock instance was first seen, for locks whose own timestamps are unusable
/// (`createLockInstanceObserver`).
#[derive(Default)]
struct LockInstanceObserver {
    seen: HashMap<PathBuf, (String, f64)>,
}

impl LockInstanceObserver {
    fn observe(&mut self, path: &Path, meta: &fs::Metadata, observed_at: f64) -> f64 {
        let identity = format!(
            "{}:{}:{}:{}",
            meta.dev(),
            meta.ino(),
            birthtime_ms(meta),
            mtime_ms(meta)
        );
        if let Some((known, first)) = self.seen.get(path)
            && *known == identity
        {
            return *first;
        }
        self.seen
            .insert(path.to_path_buf(), (identity, observed_at));
        observed_at
    }
}

enum CreateOutcome {
    Held,
    Contended,
    Failed(FsxError),
}

fn parse_lock_timestamp(value: f64, observed_at: f64) -> Option<f64> {
    (value.is_finite() && value >= 0.0 && value <= observed_at + MAX_LOCK_METADATA_CLOCK_SKEW_MS)
        .then_some(value)
}

fn parse_lock_metadata(raw: &str, observed_at: f64) -> OwnerMetadata {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return OwnerMetadata {
            created_at: None,
            pid: None,
        };
    };
    let created_at = value
        .get("createdAt")
        .and_then(serde_json::Value::as_f64)
        .and_then(|number| parse_lock_timestamp(number, observed_at));
    // Only a positive safe integer has owner semantics (0, negative, fractional or non-finite
    // pids could be mistaken for a live process and pin a corrupt lock forever).
    let pid = value.get("pid").and_then(|pid| {
        pid.as_i64().or_else(|| {
            pid.as_f64()
                .filter(|number| number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0)
                .map(|number| number as i64)
        })
    });
    OwnerMetadata {
        created_at,
        pid: pid.filter(|&pid| pid > 0),
    }
}

fn is_process_alive(pid: i64) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: kill with signal 0 only probes for the existence of the process; it sends nothing.
    let status = unsafe { libc::kill(pid, 0) };
    status == 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

fn read_lossy(path: &Path) -> io::Result<String> {
    Ok(String::from_utf8_lossy(&fs::read(path)?).into_owned())
}

fn is_owner_name(name: &OsStr) -> bool {
    let bytes = name.as_bytes();
    bytes.starts_with(b"owner-") && bytes.ends_with(b".json")
}

fn remove_file_force(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

fn is_owner_file_reclaimable(
    owner_file: &Path,
    ownerless_grace_ms: f64,
    observer: &mut LockInstanceObserver,
) -> io::Result<bool> {
    let observed_at = now_ms_f64();
    let raw = read_lossy(owner_file)?;
    let metadata = parse_lock_metadata(&raw, observed_at);
    let created_at = match metadata.created_at {
        Some(created_at) => created_at,
        None => {
            let meta = fs::metadata(owner_file)?;
            parse_lock_timestamp(mtime_ms(&meta), observed_at)
                .unwrap_or_else(|| observer.observe(owner_file, &meta, observed_at))
        }
    };
    let owner_exited = metadata.pid.is_some_and(|pid| !is_process_alive(pid));
    let ownerless_stale = metadata.pid.is_none() && observed_at - created_at >= ownerless_grace_ms;
    Ok(owner_exited || ownerless_stale)
}

/// `Ok(true)` when the lock was removed, `Ok(false)` when it must be left alone.
fn remove_abandoned_lock_inner(
    lock_file: &Path,
    ownerless_grace_ms: f64,
    observer: &mut LockInstanceObserver,
) -> io::Result<bool> {
    let lock_meta = fs::metadata(lock_file)?;
    if lock_meta.is_dir() {
        let entries: Vec<OsString> = fs::read_dir(lock_file)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<io::Result<_>>()?;
        let owners: Vec<&OsString> = entries.iter().filter(|name| is_owner_name(name)).collect();
        if owners.len() == 1 {
            let owner_file = lock_file.join(owners[0]);
            if !is_owner_file_reclaimable(&owner_file, ownerless_grace_ms, observer)? {
                return Ok(false);
            }
            // Removing by the unique owner file name doubles as an ownership check: a lock
            // directory replaced in the meantime holds a differently named owner file, and the
            // rmdir below refuses to delete a non-empty directory.
            remove_file_force(&owner_file)?;
            fs::remove_dir(lock_file)?;
            return Ok(true);
        }
        let observed_at = now_ms_f64();
        let directory_timestamp = parse_lock_timestamp(mtime_ms(&lock_meta), observed_at)
            .unwrap_or_else(|| observer.observe(lock_file, &lock_meta, observed_at));
        if observed_at - directory_timestamp < ownerless_grace_ms {
            return Ok(false);
        }
        for owner in &owners {
            if !is_owner_file_reclaimable(&lock_file.join(owner), ownerless_grace_ms, observer)? {
                return Ok(false);
            }
        }
        // A crash between mkdir and the owner write leaves an empty directory; a damaged one may
        // hold several owners. Only the entries seen now are removed, so a late new owner makes
        // the rmdir fail instead of being deleted.
        for entry in &entries {
            remove_file_force(&lock_file.join(entry))?;
        }
        fs::remove_dir(lock_file)?;
        return Ok(true);
    }
    // A lock left behind as a single file by versions before the directory protocol.
    let raw = read_lossy(lock_file)?;
    if !is_owner_file_reclaimable(lock_file, ownerless_grace_ms, observer)? {
        return Ok(false);
    }
    if read_lossy(lock_file)? != raw {
        return Ok(false);
    }
    remove_file_force(lock_file)?;
    Ok(true)
}

fn remove_abandoned_lock(
    lock_file: &Path,
    ownerless_grace_ms: f64,
    observer: &mut LockInstanceObserver,
) -> (bool, Option<io::Error>) {
    match remove_abandoned_lock_inner(lock_file, ownerless_grace_ms, observer) {
        Ok(removed) => (removed, None),
        Err(err) if has_errno(&err, libc::ENOENT) || has_errno(&err, libc::ENOTEMPTY) => {
            (false, None)
        }
        Err(err) => (false, Some(err)),
    }
}

fn try_create_lock(lock_file: &Path, owner_file: &Path, payload: &str) -> CreateOutcome {
    match fs::create_dir(lock_file) {
        Ok(()) => {}
        Err(err) if has_errno(&err, libc::EEXIST) => return CreateOutcome::Contended,
        Err(error) => {
            return CreateOutcome::Failed(FsxError::System {
                error,
                syscall: "mkdir",
                path: lock_file.to_path_buf(),
            });
        }
    }
    let claimed = (|| -> io::Result<()> {
        let created = fs::metadata(lock_file)?;
        let mut owner = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(owner_file)?;
        owner.write_all(payload.as_bytes())?;
        drop(owner);
        let current = fs::metadata(lock_file)?;
        let owners: Vec<OsString> = fs::read_dir(lock_file)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<io::Result<Vec<_>>>()?
            .into_iter()
            .filter(|name| is_owner_name(name))
            .collect();
        let ours = owner_file.file_name();
        if current.dev() != created.dev()
            || current.ino() != created.ino()
            || owners.len() != 1
            || Some(owners[0].as_os_str()) != ours
        {
            // The directory was swapped under us: behave as if mkdir had lost the race.
            return Err(io::Error::from_raw_os_error(libc::EEXIST));
        }
        Ok(())
    })();
    match claimed {
        Ok(()) => CreateOutcome::Held,
        Err(err) => {
            let _ = fs::remove_file(owner_file);
            let _ = fs::remove_dir(lock_file);
            if has_errno(&err, libc::EEXIST) || has_errno(&err, libc::ENOENT) {
                CreateOutcome::Contended
            } else {
                CreateOutcome::Failed(FsxError::Io(err))
            }
        }
    }
}

impl FileLock {
    /// Takes the lock of `path`, waiting up to `timeout` with the default retry delays.
    pub fn acquire(
        path: &Path,
        cancel: &CancelToken,
        timeout: Duration,
    ) -> Result<FileLock, FsxError> {
        let options = FileLockOptions {
            max_wait_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
            ..FileLockOptions::default()
        };
        FileLock::acquire_with(path, cancel, &options)
    }

    /// Takes the lock of `path` with explicit tuning (`acquireFileLock`). The directory that
    /// holds `path` must exist.
    pub fn acquire_with(
        path: &Path,
        cancel: &CancelToken,
        options: &FileLockOptions,
    ) -> Result<FileLock, FsxError> {
        FileLock::acquire_with_clock(path, cancel, options, &SystemClock::new())
    }

    /// [`FileLock::acquire_with`] on a clock that is handed in: its monotonic time bounds the wait
    /// and its `sleep` makes the pauses, which end when the token fires. The ages of a lock's
    /// records are still measured on the system's wall clock, because the files carry its times.
    pub fn acquire_with_clock(
        path: &Path,
        cancel: &CancelToken,
        options: &FileLockOptions,
        clock: &dyn Clock,
    ) -> Result<FileLock, FsxError> {
        let lock_file = with_suffix(path, ".lock");
        let token = format!(
            "{}-{}-{}",
            std::process::id(),
            now_ms_u64(),
            ids::random_hex(6)
        );
        let owner_file = lock_file.join(format!("owner-{token}.json"));
        let payload = format!(
            "{{\"pid\":{},\"createdAt\":{},\"token\":\"{token}\"}}\n",
            std::process::id(),
            now_ms_u64()
        );
        let max_wait_ms = options.max_wait_ms;
        let ownerless_grace_ms = options.ownerless_grace_ms.min(max_wait_ms / 2) as f64;
        let started_ms = clock.now_ms();
        let mut observer = LockInstanceObserver::default();
        let mut last_removal_error: Option<io::Error> = None;
        let timeout_error = |waited_ms: u64| FsxError::LockTimeout {
            path: path.to_path_buf(),
            lock_file: lock_file.clone(),
            waited_ms,
        };
        let mut attempt = 0usize;
        loop {
            cancel.check()?;
            match try_create_lock(&lock_file, &owner_file, &payload) {
                CreateOutcome::Held => {
                    return Ok(FileLock {
                        lock_file,
                        owner_file,
                        released: false,
                    });
                }
                CreateOutcome::Failed(err) => return Err(err),
                CreateOutcome::Contended => {}
            }
            let elapsed_ms = clock.now_ms().saturating_sub(started_ms);
            if elapsed_ms >= max_wait_ms {
                // Past the limit the lock is not examined again: a damaged ownerless lock that
                // crosses its grace exactly now must not be deleted from under a newer writer.
                return Err(removal_or_timeout(
                    last_removal_error.take(),
                    timeout_error(elapsed_ms),
                ));
            }
            let (removed, removal_error) =
                remove_abandoned_lock(&lock_file, ownerless_grace_ms, &mut observer);
            if removed {
                attempt += 1;
                continue;
            }
            if let Some(err) = removal_error {
                last_removal_error = Some(err);
            }
            let remaining_ms = max_wait_ms.saturating_sub(elapsed_ms);
            if options.retry_delays_ms.is_empty() || remaining_ms == 0 {
                return Err(removal_or_timeout(
                    last_removal_error.take(),
                    timeout_error(elapsed_ms),
                ));
            }
            let delay_ms = options.retry_delays_ms[attempt.min(options.retry_delays_ms.len() - 1)];
            let pause_ms = delay_ms.min(remaining_ms);
            if pause_ms > 0 {
                clock.sleep(Duration::from_millis(pause_ms), cancel)?;
            }
            attempt += 1;
        }
    }

    /// The lock directory (`<file>.lock`).
    pub fn lock_path(&self) -> &Path {
        &self.lock_file
    }

    /// The owner record inside the lock directory.
    pub fn owner_path(&self) -> &Path {
        &self.owner_file
    }

    /// Releases the lock now.
    pub fn release(mut self) {
        self.release_inner();
    }

    fn release_inner(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        // Only this holder's owner file is removed: when the lock was taken over meanwhile, the
        // later holder's record is untouched and the rmdir fails on the non-empty directory.
        let _ = fs::remove_file(&self.owner_file);
        let _ = fs::remove_dir(&self.lock_file);
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        self.release_inner();
    }
}

/// A permission-class removal error wins over the plain timeout (as in the TypeScript).
fn removal_or_timeout(removal_error: Option<io::Error>, timeout: FsxError) -> FsxError {
    match removal_error {
        Some(err) if has_errno(&err, libc::EACCES) || has_errno(&err, libc::EPERM) => {
            FsxError::Io(err)
        }
        _ => timeout,
    }
}

/// Runs `task` while holding the lock of `path` (`withAtomicFileLock`).
pub fn with_atomic_file_lock<T>(
    path: &Path,
    cancel: &CancelToken,
    options: &FileLockOptions,
    task: impl FnOnce() -> T,
) -> Result<T, FsxError> {
    let lock = FileLock::acquire_with(path, cancel, options)?;
    let value = task();
    lock.release();
    Ok(value)
}

struct QueueState {
    next_ticket: u64,
    queues: HashMap<PathBuf, VecDeque<u64>>,
}

fn queue_registry() -> &'static (Mutex<QueueState>, Condvar) {
    static REGISTRY: OnceLock<(Mutex<QueueState>, Condvar)> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        (
            Mutex::new(QueueState {
                next_ticket: 0,
                queues: HashMap::new(),
            }),
            Condvar::new(),
        )
    })
}

/// A place in the in-process queue of one path; leaving the queue is done on drop.
struct QueueTicket {
    path: PathBuf,
    ticket: u64,
}

impl QueueTicket {
    fn leave(path: &Path, ticket: u64) {
        let (mutex, condvar) = queue_registry();
        let mut state = relock(mutex);
        if let Some(queue) = state.queues.get_mut(path) {
            queue.retain(|&queued| queued != ticket);
            if queue.is_empty() {
                state.queues.remove(path);
            }
        }
        drop(state);
        condvar.notify_all();
    }

    fn wait_turn(path: &Path, cancel: &CancelToken) -> Result<QueueTicket, FsxError> {
        let (mutex, condvar) = queue_registry();
        // Registered before the queue lock is taken: an already-cancelled token runs the
        // callback immediately, and it takes that lock itself.
        let _wake = cancel.on_cancel(move |_| {
            drop(relock(mutex));
            condvar.notify_all();
        });
        let mut state = relock(mutex);
        let ticket = state.next_ticket;
        state.next_ticket += 1;
        state
            .queues
            .entry(path.to_path_buf())
            .or_default()
            .push_back(ticket);
        loop {
            if state.queues.get(path).and_then(|queue| queue.front()) == Some(&ticket) {
                return Ok(QueueTicket {
                    path: path.to_path_buf(),
                    ticket,
                });
            }
            if let Err(err) = cancel.check() {
                drop(state);
                QueueTicket::leave(path, ticket);
                return Err(err.into());
            }
            state = condvar
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

impl Drop for QueueTicket {
    fn drop(&mut self) {
        QueueTicket::leave(&self.path, self.ticket);
    }
}

/// Runs `task` while holding the lock of `path` (`withFileLock` of `privateFilePersistence.ts`):
/// callers of one process queue up first (first come, first served) so that only the head of the
/// queue polls for the inter-process lock; the parent directory is created if needed.
pub fn with_file_lock<T>(
    path: &Path,
    cancel: &CancelToken,
    options: &FileLockOptions,
    task: impl FnOnce() -> T,
) -> Result<T, FsxError> {
    let _turn = QueueTicket::wait_turn(path, cancel)?;
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    with_atomic_file_lock(path, cancel, options, task)
}

// ---------------------------------------------------------------------------------------------
// Atomic writes
// ---------------------------------------------------------------------------------------------

/// Tuning of [`atomic_write_text`] (the options of `atomicWriteText`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomicWriteOptions {
    /// Permission bits of the new file (subject to the umask, like `writeFile`'s `mode`);
    /// `None` leaves the default of `0o666`.
    pub mode: Option<u32>,
    /// Hold the inter-process lock of the target while writing (`useFileLock !== false`).
    pub use_file_lock: bool,
    /// Lock tuning.
    pub lock: FileLockOptions,
    /// Pauses before retrying a rename that failed with `EPERM`, `EBUSY` or `EACCES`.
    pub rename_retry_delays_ms: Vec<u64>,
    /// Leftover temp files of the same target older than this are deleted.
    pub temp_file_stale_ms: u64,
}

impl Default for AtomicWriteOptions {
    fn default() -> Self {
        AtomicWriteOptions {
            mode: None,
            use_file_lock: true,
            lock: FileLockOptions::default(),
            rename_retry_delays_ms: if cfg!(windows) {
                DEFAULT_RENAME_RETRY_DELAYS_MS.to_vec()
            } else {
                Vec::new()
            },
            temp_file_stale_ms: DEFAULT_TEMP_FILE_STALE_MS,
        }
    }
}

fn file_name_or_err(path: &Path) -> io::Result<&OsStr> {
    path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("not a file path: {}", path.display()),
        )
    })
}

fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn write_temp_file(temp: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    if let Some(mode) = mode {
        options.mode(mode);
    }
    let mut file = options.open(temp)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn is_retryable_rename_error(err: &io::Error) -> bool {
    has_errno(err, libc::EPERM) || has_errno(err, libc::EBUSY) || has_errno(err, libc::EACCES)
}

fn rename_with_retry(
    temp: &Path,
    target: &Path,
    retry_delays_ms: &[u64],
    cancel: &CancelToken,
) -> Result<(), FsxError> {
    let mut attempt = 0usize;
    loop {
        match fs::rename(temp, target) {
            Ok(()) => return Ok(()),
            Err(err) => match retry_delays_ms.get(attempt) {
                Some(&delay) if is_retryable_rename_error(&err) => {
                    sleep_cancellable(cancel, delay)?;
                    attempt += 1;
                }
                _ => return Err(FsxError::Io(err)),
            },
        }
    }
}

/// Makes the rename itself durable; best effort, a directory that cannot be synced is ignored.
fn sync_directory(dir: &Path) {
    if let Ok(handle) = File::open(dir) {
        let _ = handle.sync_all();
    }
}

/// Whether `middle`, what stands between `<name>.` and `.tmp`, is what a writer puts there.
fn is_middle_of_a_writer(middle: &[u8]) -> bool {
    let is_digits = |part: &[u8]| !part.is_empty() && part.iter().all(u8::is_ascii_digit);
    let is_hex = |byte: &u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    let is_base36 = |byte: &u8| byte.is_ascii_digit() || byte.is_ascii_lowercase();
    let parts: Vec<&[u8]> = middle.split(|byte| *byte == b'.').collect();
    match parts.as_slice() {
        [pid, millis, random] if is_digits(pid) && is_digits(millis) => {
            let of_the_port = random.len() == 12 && random.iter().all(is_hex);
            let of_the_original =
                millis.len() == 13 && !random.is_empty() && random.iter().all(is_base36);
            of_the_port || of_the_original
        }
        [uuid] => {
            uuid.len() == 36
                && uuid[14] == b'4'
                && matches!(uuid[19], b'8' | b'9' | b'a' | b'b')
                && uuid.iter().enumerate().all(|(index, byte)| match index {
                    8 | 13 | 18 | 23 => *byte == b'-',
                    _ => is_hex(byte),
                })
        }
        _ => false,
    }
}

/// Deletes the temporary files that a killed writer left beside `target` and that are at least
/// `stale_ms` old at `now_ms` (by their time of change, in milliseconds since the epoch), but for
/// `exclude`. Best effort: nothing that fails here is an error.
///
/// ONLY NAMES OF A FORM THAT A WRITER MAKES ARE TAKEN:
/// 1. `<name>.<digits>.<digits>.<12 of 0-9a-f>.tmp`: [`atomic_write_text`] of this file and
///    crates/zc-services/src/fs/atomic_file_utils.rs (process id, milliseconds, random part);
/// 2. `<name>.<digits>.<13 digits>.<1 or more of 0-9a-z>.tmp`: the original's atomicFileUtils.ts.
///    Its random part has no fixed length, so the thirteen digits of the milliseconds are what
///    tells it from a user's name;
/// 3. `<name>.<uuid v4>.tmp`: `write_text_file` of crates/zc-adapters/src/workflow/index.rs.
///
/// RECORDED DEVIATION: the original takes every `<name>.*.tmp` of that age, a user's own
/// `settings.json.mine.tmp` too (row `sweep` of lanes/t26/atomic_file_probe.out). A name that
/// cannot be told from a user's is never taken, so `<name>.<pid>.tmp` of
/// crates/zc-services/src/data_root/ownership.rs stays.
pub fn cleanup_stale_temp_files(target: &Path, exclude: &Path, stale_ms: u64, now_ms: f64) {
    let Some(base) = target.file_name() else {
        return;
    };
    let mut prefix = base.to_os_string();
    prefix.push(".");
    let Ok(entries) = fs::read_dir(parent_dir(target)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let middle = name
            .as_bytes()
            .strip_prefix(prefix.as_bytes())
            .and_then(|rest| rest.strip_suffix(b".tmp"));
        if !middle.is_some_and(is_middle_of_a_writer) {
            continue;
        }
        let path = entry.path();
        if path == exclude {
            continue;
        }
        if let Ok(meta) = fs::metadata(&path)
            && now_ms - mtime_ms(&meta) >= stale_ms as f64
        {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Writes `bytes` to `path` atomically: a temporary file in the same directory (so the rename
/// never crosses a file system) is written, flushed to disk and renamed over the target; the
/// parent directory is created if needed. A reader sees the old or the new content, never a mix.
/// No lock is taken; use [`atomic_write_text`] for the locked form.
pub fn atomic_write(path: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
    let options = AtomicWriteOptions {
        mode,
        use_file_lock: false,
        ..AtomicWriteOptions::default()
    };
    atomic_write_text(path, bytes, &options, &CancelToken::new()).map_err(io::Error::from)
}

/// Port of `atomicWriteText` (for any bytes): creates the parent directory, takes the target's
/// file lock unless `use_file_lock` is off, deletes stale temporary files of this target, writes
/// `<name>.<pid>.<ms>.<random>.tmp` beside it and renames it over the target. The temporary file
/// is removed again when anything fails.
pub fn atomic_write_text(
    path: &Path,
    content: impl AsRef<[u8]>,
    options: &AtomicWriteOptions,
    cancel: &CancelToken,
) -> Result<(), FsxError> {
    let bytes = content.as_ref();
    let dir = parent_dir(path);
    let mut temp_name = file_name_or_err(path)?.to_os_string();
    temp_name.push(format!(
        ".{}.{}.{}.tmp",
        std::process::id(),
        now_ms_u64(),
        ids::random_hex(6)
    ));
    let temp = dir.join(temp_name);
    fs::create_dir_all(&dir)?;
    let lock = if options.use_file_lock {
        Some(FileLock::acquire_with(path, cancel, &options.lock)?)
    } else {
        None
    };
    cleanup_stale_temp_files(path, &temp, options.temp_file_stale_ms, now_ms_f64());
    let written = write_temp_file(&temp, bytes, options.mode)
        .map_err(FsxError::Io)
        .and_then(|()| rename_with_retry(&temp, path, &options.rename_retry_delays_ms, cancel));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    } else {
        sync_directory(&dir);
    }
    drop(lock);
    written
}

/// Port of `atomicWritePrivateTextFile`: an atomic write with mode `0o600` through the hidden
/// temporary file `.<name>.<pid>.<ms>.<random>.tmp`, without a lock.
pub fn atomic_write_private(
    path: &Path,
    bytes: &[u8],
    cancel: &CancelToken,
) -> Result<(), FsxError> {
    let dir = parent_dir(path);
    let mut temp_name = OsString::from(".");
    temp_name.push(file_name_or_err(path)?);
    temp_name.push(format!(
        ".{}.{}.{}.tmp",
        std::process::id(),
        now_ms_u64(),
        ids::random_hex(8)
    ));
    let temp = dir.join(temp_name);
    fs::create_dir_all(&dir)?;
    let retry = AtomicWriteOptions::default().rename_retry_delays_ms;
    let written = write_temp_file(&temp, bytes, Some(0o600))
        .map_err(FsxError::Io)
        .and_then(|()| rename_with_retry(&temp, path, &retry, cancel));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    } else {
        sync_directory(&dir);
    }
    written
}

/// Whether this process may execute what stands at `path`: node's `accessSync(path, X_OK)`, with
/// an error read as `false`.
///
/// It is the system's `access`, so it asks for the REAL user and group, as node does, and not for
/// the effective ones. A link is followed. A directory with the bit answers `true`, as in the
/// original, where the start then fails. A path that holds a NUL is `false`.
///
/// Outside unix it answers whether the path exists, which is what node's X_OK does on Windows:
/// read, not probed.
pub fn can_execute(path: &Path) -> bool {
    #[cfg(unix)]
    {
        let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: the pointer is to a buffer that ends in a NUL and outlives the call; the call
        // writes nothing.
        unsafe { libc::access(path.as_ptr(), libc::X_OK) == 0 }
    }
    #[cfg(not(unix))]
    {
        path.exists()
    }
}

#[cfg(test)]
mod can_execute_tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::scratch::Scratch;
    use super::*;

    #[test]
    fn a_path_is_executable_as_access_says() {
        let tree = Scratch::new("can-execute");
        let at = |name: &str| tree.path().join(name);
        for (name, mode) in [("with-the-bit", 0o700), ("without-it", 0o600)] {
            fs::write(at(name), "").expect("the file is written");
            fs::set_permissions(at(name), fs::Permissions::from_mode(mode))
                .expect("the mode is set");
        }
        fs::create_dir(at("directory")).expect("the directory is made");
        symlink(at("with-the-bit"), at("link-to-it")).expect("the link is made");
        symlink(at("without-it"), at("link-without")).expect("the link is made");

        let cases = [
            ("with-the-bit", true),
            ("without-it", false),
            ("directory", true),
            ("missing", false),
            ("with-the-bit\0", false),
            ("link-to-it", true),
            ("link-without", false),
        ];
        let wrong: Vec<&str> = cases
            .iter()
            .filter(|(name, expected)| can_execute(&at(name)) != *expected)
            .map(|(name, _)| *name)
            .collect();
        assert!(wrong.is_empty(), "wrong for {wrong:?}");
    }
}

#[cfg(test)]
pub(crate) mod scratch {
    //! Per-test scratch directories under the cargo target directory (never the system
    //! temporary directory).

    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    /// A fresh directory that is deleted again when the value is dropped.
    pub(crate) struct Scratch {
        dir: PathBuf,
    }

    impl Scratch {
        pub(crate) fn new(name: &str) -> Scratch {
            let base = std::env::var_os("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .or_else(|| std::env::current_dir().ok())
                .unwrap_or_default();
            let dir = base.join("target-test-scratch").join(format!(
                "{name}-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            std::fs::create_dir_all(&dir).expect("the scratch directory can be created");
            Scratch { dir }
        }

        pub(crate) fn path(&self) -> &Path {
            &self.dir
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::scratch::Scratch;
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    fn fast_lock(max_wait_ms: u64) -> FileLockOptions {
        FileLockOptions {
            retry_delays_ms: vec![2, 4, 8],
            ownerless_grace_ms: 20,
            max_wait_ms,
        }
    }

    fn owner_files(lock_dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(lock_dir)
            .expect("the lock directory exists")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn tilde_expansion_follows_the_typescript_helpers() {
        let Some(home) = home_dir() else {
            return;
        };
        assert_eq!(expand_tilde("~"), home);
        assert_eq!(expand_tilde("~/.polybius/cli"), home.join(".polybius/cli"));
        assert_eq!(expand_tilde("~//x"), home.join("x"));
        assert_eq!(expand_tilde("~\\x"), home.join("x"));
        assert_eq!(expand_tilde("~other/x"), PathBuf::from("~other/x"));
        assert_eq!(expand_tilde("/abs/~/x"), PathBuf::from("/abs/~/x"));
        assert_eq!(expand_tilde("rel"), PathBuf::from("rel"));
    }

    #[test]
    fn optional_reads_distinguish_missing_from_failing() {
        let scratch = Scratch::new("fsx-read");
        let file = scratch.path().join("a.txt");
        assert_eq!(
            read_to_string_if_exists(&file).expect("missing is fine"),
            None
        );
        fs::write(&file, b"caf\xc3\xa9 \xff").expect("write");
        assert_eq!(
            read_to_string_if_exists(&file).expect("read"),
            Some("caf\u{e9} \u{fffd}".to_string())
        );
        assert_eq!(
            read_if_exists(&file).expect("read"),
            Some(b"caf\xc3\xa9 \xff".to_vec())
        );
        let err = read_to_string_if_exists(scratch.path()).expect_err("a directory cannot be read");
        assert_eq!(io_error_code(&err), Some("EISDIR"));
        let through_file = file.join("child");
        let err = read_to_string_if_exists(&through_file).expect_err("ENOTDIR is not 'missing'");
        assert_eq!(io_error_code(&err), Some("ENOTDIR"));
    }

    #[test]
    fn atomic_write_replaces_content_and_leaves_no_temp_file() {
        let scratch = Scratch::new("fsx-atomic");
        let target = scratch.path().join("deep/er/config.json");
        atomic_write(&target, b"one", Some(0o600)).expect("first write");
        assert_eq!(fs::read(&target).expect("read"), b"one");
        assert_eq!(fs::metadata(&target).expect("meta").mode() & 0o777, 0o600);
        atomic_write(&target, b"two two", None).expect("second write");
        assert_eq!(fs::read(&target).expect("read"), b"two two");
        let names = owner_files(target.parent().expect("parent"));
        assert_eq!(
            names,
            vec!["config.json".to_string()],
            "no temp or lock leftovers"
        );
    }

    #[test]
    fn atomic_write_text_takes_and_releases_the_lock() {
        let scratch = Scratch::new("fsx-atomic-lock");
        let target = scratch.path().join("state.json");
        let options = AtomicWriteOptions::default();
        atomic_write_text(&target, b"{}", &options, &CancelToken::new()).expect("write");
        assert_eq!(fs::read(&target).expect("read"), b"{}");
        assert_eq!(owner_files(scratch.path()), vec!["state.json".to_string()]);
    }

    #[test]
    fn atomic_write_private_is_mode_600_and_hides_its_temp_file() {
        let scratch = Scratch::new("fsx-private");
        let target = scratch.path().join("cred.json");
        atomic_write_private(&target, b"secret", &CancelToken::new()).expect("write");
        assert_eq!(fs::read(&target).expect("read"), b"secret");
        assert_eq!(fs::metadata(&target).expect("meta").mode() & 0o777, 0o600);
        assert_eq!(owner_files(scratch.path()), vec!["cred.json".to_string()]);
    }

    #[test]
    fn failed_write_cleans_up_its_temp_file() {
        let scratch = Scratch::new("fsx-fail");
        let target = scratch.path().join("is-a-dir");
        fs::create_dir(&target).expect("mkdir");
        fs::write(target.join("keep"), b"x").expect("write");
        let err =
            atomic_write(&target, b"data", None).expect_err("renaming over a directory fails");
        assert!(
            matches!(err.raw_os_error(), Some(libc::EISDIR | libc::ENOTEMPTY)),
            "{err}"
        );
        assert_eq!(owner_files(scratch.path()), vec!["is-a-dir".to_string()]);
    }

    #[test]
    fn stale_temp_files_of_the_same_target_are_deleted_and_fresh_ones_kept() {
        let scratch = Scratch::new("fsx-stale");
        let target = scratch.path().join("data.json");
        let old = scratch.path().join("data.json.1.2.0123456789ab.tmp");
        let fresh = scratch.path().join("data.json.1.3.0123456789ac.tmp");
        let other = scratch.path().join("other.json.1.2.0123456789ab.tmp");
        for path in [&old, &fresh, &other] {
            fs::write(path, b"x").expect("write");
        }
        let two_minutes_ago = SystemTime::now() - Duration::from_secs(120);
        for path in [&old, &other] {
            let file = OpenOptions::new().write(true).open(path).expect("open");
            file.set_modified(two_minutes_ago).expect("set mtime");
        }
        atomic_write(&target, b"v", None).expect("write");
        assert!(!old.exists(), "stale temp of the target is removed");
        assert!(
            fresh.exists(),
            "a young temp may belong to a running writer"
        );
        assert!(other.exists(), "other targets' temp files are not touched");
    }

    /// Makes `names` two minutes old, writes both targets, answers which of `names` still stand.
    fn survivors_of_the_sweep<'a>(scratch: &Scratch, names: &[&'a str]) -> Vec<&'a str> {
        let two_minutes_ago = SystemTime::now() - Duration::from_secs(120);
        for name in names {
            let file = File::create(scratch.path().join(name)).expect("created");
            file.set_modified(two_minutes_ago).expect("set mtime");
        }
        for target in ["data.json", "settings.json"] {
            atomic_write(&scratch.path().join(target), b"v", None).expect("write");
        }
        names
            .iter()
            .copied()
            .filter(|name| scratch.path().join(name).exists())
            .collect()
    }

    #[test]
    fn an_old_file_whose_name_no_writer_makes_survives_the_sweep() {
        let scratch = Scratch::new("fsx-sweep-users");
        let names = [
            "data.json.1.2.abc.tmp",
            "data.json.2026.12.final.tmp",
            "settings.json.mine.tmp",
            "data.json.2026.tmp",
            "data.json.tmp",
            "data.json.1.2.0123456789AB.tmp",
            "data.json.1.2.0123456789ab.more.tmp",
            "data.json..2.0123456789ab.tmp",
            "data.json.1.1766000000000..tmp",
            "data.json.1.1766000000000.Final.tmp",
            "data.json.0f8fad5b-d9cb-169f-a165-70867728950e.tmp",
        ];
        assert_eq!(survivors_of_the_sweep(&scratch, &names), names);
    }

    #[test]
    fn an_old_temp_file_of_every_writer_is_swept() {
        let scratch = Scratch::new("fsx-sweep-writers");
        let names = [
            "data.json.12.345.0123456789ab.tmp",
            "data.json.12.1766000000000.x.tmp",
            "data.json.12.1766000000000.k3j9z0q1w8e.tmp",
            "data.json.0f8fad5b-d9cb-469f-a165-70867728950e.tmp",
        ];
        assert_eq!(survivors_of_the_sweep(&scratch, &names), [""; 0]);
    }

    #[test]
    fn lock_creates_the_owner_record_and_release_removes_everything() {
        let scratch = Scratch::new("fsx-lock");
        let target = scratch.path().join("f.json");
        let lock =
            FileLock::acquire(&target, &CancelToken::new(), Duration::from_secs(1)).expect("lock");
        assert_eq!(lock.lock_path(), scratch.path().join("f.json.lock"));
        let owners = owner_files(lock.lock_path());
        assert_eq!(owners.len(), 1);
        assert!(owners[0].starts_with("owner-") && owners[0].ends_with(".json"));
        let record = fs::read_to_string(lock.owner_path()).expect("owner record");
        assert!(record.ends_with("}\n"));
        let json: serde_json::Value = serde_json::from_str(&record).expect("owner record is JSON");
        assert_eq!(json["pid"], serde_json::json!(std::process::id()));
        assert!(json["createdAt"].as_f64().is_some_and(|ms| ms > 1.6e12));
        assert!(owners[0].contains(json["token"].as_str().expect("token")));
        let keys: Vec<&str> = json
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            vec!["pid", "createdAt", "token"],
            "key order is part of the protocol"
        );
        lock.release();
        assert!(!scratch.path().join("f.json.lock").exists());
    }

    #[test]
    fn a_held_lock_times_out_with_the_documented_error() {
        let scratch = Scratch::new("fsx-timeout");
        let target = scratch.path().join("f.json");
        let held =
            FileLock::acquire(&target, &CancelToken::new(), Duration::from_secs(1)).expect("lock");
        let err =
            FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(40)).expect_err("busy");
        assert_eq!(err.code(), Some(FILE_LOCK_TIMEOUT_ERROR_CODE));
        let text = err.to_string();
        assert!(text.starts_with("Timed out after "), "{text}");
        assert!(
            text.contains("ms waiting for the ZCode file lock: "),
            "{text}"
        );
        assert!(
            text.contains(&format!("{}", scratch.path().join("f.json.lock").display())),
            "{text}"
        );
        drop(held);
        FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(40))
            .expect("free again")
            .release();
    }

    /// A clock that moves by itself: each sleep is noted, the test's step runs, time jumps on.
    struct PacedClock<'a> {
        inner: zc_rt::FakeClock,
        pauses: Mutex<Vec<u64>>,
        at_pause: Box<dyn Fn(usize) + Send + Sync + 'a>,
    }

    impl<'a> PacedClock<'a> {
        fn new(at_pause: impl Fn(usize) + Send + Sync + 'a) -> Self {
            PacedClock {
                inner: zc_rt::FakeClock::new(0),
                pauses: Mutex::new(Vec::new()),
                at_pause: Box::new(at_pause),
            }
        }

        fn pauses(&self) -> Vec<u64> {
            relock(&self.pauses).clone()
        }
    }

    impl Clock for PacedClock<'_> {
        fn now_ms(&self) -> u64 {
            self.inner.now_ms()
        }

        fn wall_ms(&self) -> i64 {
            self.inner.wall_ms()
        }

        fn sleep(&self, duration: Duration, cancel: &CancelToken) -> zc_rt::RtResult<()> {
            let count = {
                let mut pauses = relock(&self.pauses);
                pauses.push(duration.as_millis() as u64);
                pauses.len()
            };
            (self.at_pause)(count);
            self.inner.advance(duration);
            cancel.check()
        }

        fn schedule(&self, after: Duration, task: Box<dyn FnOnce() + Send>) -> zc_rt::Scheduled {
            self.inner.schedule(after, task)
        }
    }

    fn default_pauses_for_a_second() -> FileLockOptions {
        FileLockOptions {
            max_wait_ms: 1_000,
            ..FileLockOptions::default()
        }
    }

    #[test]
    fn a_lock_wait_runs_on_the_clock_that_is_handed_in() {
        let scratch = Scratch::new("fsx-clock-timeout");
        let target = scratch.path().join("f.json");
        let _held =
            FileLock::acquire(&target, &CancelToken::new(), Duration::from_secs(1)).expect("lock");
        let clock = PacedClock::new(|_| {});
        let options = default_pauses_for_a_second();
        let err = FileLock::acquire_with_clock(&target, &CancelToken::new(), &options, &clock)
            .expect_err("busy");
        assert_eq!(clock.pauses(), [25, 50, 100, 200, 400, 225]);
        assert!(matches!(
            err,
            FsxError::LockTimeout {
                waited_ms: 1_000,
                ..
            }
        ));
    }

    #[test]
    fn a_lock_that_falls_free_during_a_pause_is_taken_at_the_next_attempt() {
        let scratch = Scratch::new("fsx-clock-free");
        let target = scratch.path().join("f.json");
        let held =
            FileLock::acquire(&target, &CancelToken::new(), Duration::from_secs(1)).expect("lock");
        let held = Mutex::new(Some(held));
        let clock = PacedClock::new(|pause| {
            if pause == 3 {
                drop(relock(&held).take());
            }
        });
        let options = default_pauses_for_a_second();
        let taken = FileLock::acquire_with_clock(&target, &CancelToken::new(), &options, &clock);
        assert!(taken.is_ok(), "the lock is taken once it is free");
        assert_eq!(clock.pauses(), [25, 50, 100]);
    }

    #[test]
    fn a_token_that_fires_in_a_pause_ends_the_wait_and_leaves_the_holders_lock() {
        let scratch = Scratch::new("fsx-clock-cancel");
        let target = scratch.path().join("f.json");
        let held =
            FileLock::acquire(&target, &CancelToken::new(), Duration::from_secs(1)).expect("lock");
        let owner = owner_files(held.lock_path());
        let cancel = CancelToken::new();
        let clock = PacedClock::new(|pause| {
            if pause == 2 {
                cancel.cancel(CancelReason::Shutdown);
            }
        });
        let options = default_pauses_for_a_second();
        let err = FileLock::acquire_with_clock(&target, &cancel, &options, &clock)
            .expect_err("cancelled");
        assert!(err.is_cancelled(), "a cancelled wait is no timeout");
        assert_eq!(clock.pauses(), [25, 50]);
        assert_eq!(owner_files(held.lock_path()), owner);
    }

    #[test]
    fn a_lock_with_no_retry_delays_makes_one_attempt() {
        let scratch = Scratch::new("fsx-one-attempt");
        let target = scratch.path().join("f.json");
        let _held =
            FileLock::acquire(&target, &CancelToken::new(), Duration::from_secs(1)).expect("lock");
        let options = FileLockOptions {
            retry_delays_ms: Vec::new(),
            ..fast_lock(10_000)
        };
        let started = Instant::now();
        let err = FileLock::acquire_with(&target, &CancelToken::new(), &options).expect_err("busy");
        assert!(matches!(err, FsxError::LockTimeout { .. }));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_lock_directory_that_cannot_be_made_names_the_call_and_the_path() {
        let scratch = Scratch::new("fsx-no-parent");
        let target = scratch.path().join("missing").join("f.json");
        let err = FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(40))
            .expect_err("the parent directory is missing");
        assert_eq!(
            err.to_string(),
            format!(
                "ENOENT: no such file or directory, mkdir '{}.lock'",
                target.display()
            )
        );
        assert_eq!(err.code(), Some("ENOENT"));
        assert!(std::error::Error::source(&err).is_some());
        assert_eq!(
            io::Error::from(err).raw_os_error(),
            Some(libc::ENOENT),
            "the conversion keeps the system's number"
        );
    }

    #[test]
    fn a_lock_of_an_exited_process_is_reclaimed_at_once() {
        let scratch = Scratch::new("fsx-dead-owner");
        let target = scratch.path().join("f.json");
        let lock_dir = scratch.path().join("f.json.lock");
        fs::create_dir(&lock_dir).expect("mkdir");
        let owner = lock_dir.join("owner-dead.json");
        let record = format!(
            "{{\"pid\":2147483646,\"createdAt\":{},\"token\":\"dead\"}}\n",
            now_ms_u64()
        );
        fs::write(&owner, record).expect("write owner");
        let _lock = FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(2_000))
            .expect("reclaimed");
        assert!(!owner.exists());
        assert_eq!(owner_files(&lock_dir).len(), 1);
    }

    #[test]
    fn a_lock_of_a_live_process_is_respected() {
        let scratch = Scratch::new("fsx-live-owner");
        let target = scratch.path().join("f.json");
        let lock_dir = scratch.path().join("f.json.lock");
        fs::create_dir(&lock_dir).expect("mkdir");
        let owner = lock_dir.join("owner-live.json");
        let record = format!(
            "{{\"pid\":{},\"createdAt\":1,\"token\":\"live\"}}\n",
            std::process::id()
        );
        fs::write(&owner, record).expect("write owner");
        let err =
            FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(60)).expect_err("busy");
        assert!(matches!(err, FsxError::LockTimeout { .. }));
        assert!(owner.exists(), "a live owner's record must survive");
    }

    #[test]
    fn ownerless_locks_wait_for_the_grace_then_are_reclaimed() {
        let scratch = Scratch::new("fsx-ownerless");
        let target = scratch.path().join("f.json");
        let lock_dir = scratch.path().join("f.json.lock");
        // An empty directory: the creator crashed between mkdir and the owner write.
        fs::create_dir(&lock_dir).expect("mkdir");
        let started = Instant::now();
        let lock = FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(2_000))
            .expect("reclaimed");
        assert!(
            started.elapsed() >= Duration::from_millis(8),
            "the grace period is honoured"
        );
        lock.release();
        // An owner record that is not JSON counts as ownerless too.
        fs::create_dir(&lock_dir).expect("mkdir");
        fs::write(lock_dir.join("owner-junk.json"), b"not json").expect("write");
        FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(2_000))
            .expect("junk reclaimed")
            .release();
        // A record with a nonsense pid counts as ownerless (the pid must be a positive integer).
        for pid in ["0", "-5", "1.5", "\"7\"", "null"] {
            fs::create_dir(&lock_dir).expect("mkdir");
            let record = format!("{{\"pid\":{pid},\"createdAt\":1,\"token\":\"t\"}}");
            fs::write(lock_dir.join("owner-odd.json"), record).expect("write");
            FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(2_000))
                .unwrap_or_else(|err| panic!("pid {pid} not reclaimed: {err}"))
                .release();
        }
    }

    #[test]
    fn a_legacy_single_file_lock_is_reclaimed() {
        let scratch = Scratch::new("fsx-legacy");
        let target = scratch.path().join("f.json");
        fs::write(
            scratch.path().join("f.json.lock"),
            "{\"pid\":2147483646,\"createdAt\":1}",
        )
        .expect("write");
        let lock = FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(2_000))
            .expect("reclaimed");
        assert!(lock.lock_path().is_dir());
    }

    #[test]
    fn a_missing_parent_directory_is_an_error_not_a_timeout() {
        let scratch = Scratch::new("fsx-noparent");
        let target = scratch.path().join("missing/f.json");
        let err = FileLock::acquire_with(&target, &CancelToken::new(), &fast_lock(50))
            .expect_err("no dir");
        assert_eq!(err.code(), Some("ENOENT"));
    }

    #[test]
    fn cancellation_ends_a_lock_wait_promptly() {
        let scratch = Scratch::new("fsx-cancel");
        let target = scratch.path().join("f.json");
        let _held =
            FileLock::acquire(&target, &CancelToken::new(), Duration::from_secs(1)).expect("lock");
        let cancel = CancelToken::new();
        let remote = cancel.clone();
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            remote.cancel(CancelReason::User);
        });
        let options = FileLockOptions {
            retry_delays_ms: vec![5_000],
            ..fast_lock(60_000)
        };
        let started = Instant::now();
        let err = FileLock::acquire_with(&target, &cancel, &options).expect_err("cancelled");
        assert!(err.is_cancelled(), "{err}");
        assert!(started.elapsed() < Duration::from_secs(3));
        trigger.join().expect("trigger thread");
        let err =
            FileLock::acquire_with(&target, &cancel, &options).expect_err("already cancelled");
        assert!(err.is_cancelled());
    }

    #[test]
    fn the_lock_serialises_read_modify_write_across_threads() {
        let scratch = Scratch::new("fsx-counter");
        let target = scratch.path().join("counter.txt");
        fs::write(&target, "0").expect("seed");
        let threads = 6;
        let rounds = 20;
        let options = Arc::new(FileLockOptions {
            retry_delays_ms: vec![1, 2, 4],
            ..fast_lock(30_000)
        });
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                let target = target.clone();
                let options = options.clone();
                std::thread::spawn(move || {
                    for _ in 0..rounds {
                        with_atomic_file_lock(&target, &CancelToken::new(), &options, || {
                            let value: u32 = fs::read_to_string(&target)
                                .expect("read")
                                .trim()
                                .parse()
                                .expect("number");
                            fs::write(&target, (value + 1).to_string()).expect("write");
                        })
                        .expect("lock");
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("worker");
        }
        assert_eq!(
            fs::read_to_string(&target).expect("read"),
            (threads * rounds).to_string()
        );
        assert!(!scratch.path().join("counter.txt.lock").exists());
    }

    #[test]
    fn with_file_lock_queues_in_process_callers_first_come_first_served() {
        let scratch = Scratch::new("fsx-fifo");
        let target = scratch.path().join("q.json");
        let order = Arc::new(Mutex::new(Vec::new()));
        let gate = Arc::new(Mutex::new(()));
        let options = Arc::new(fast_lock(30_000));
        let blocker = relock(&gate);
        let mut handles = Vec::new();
        for index in 0..4 {
            let (thread_target, order, gate, options) =
                (target.clone(), order.clone(), gate.clone(), options.clone());
            handles.push(std::thread::spawn(move || {
                with_file_lock(&thread_target, &CancelToken::new(), &options, || {
                    relock(&order).push(index);
                    drop(relock(&gate));
                })
                .expect("queued lock");
            }));
            // Give each thread time to enter the queue before the next one starts.
            let started = Instant::now();
            while relock(&queue_registry().0)
                .queues
                .get(&target)
                .map_or(0, VecDeque::len)
                < index + 1
            {
                assert!(
                    started.elapsed() < Duration::from_secs(5),
                    "thread {index} never queued"
                );
                std::thread::yield_now();
            }
        }
        drop(blocker);
        for handle in handles {
            handle.join().expect("worker");
        }
        assert_eq!(*relock(&order), vec![0, 1, 2, 3]);
        assert!(
            !relock(&queue_registry().0).queues.contains_key(&target),
            "the queue is empty again"
        );
    }

    #[test]
    fn a_cancelled_queue_waiter_leaves_the_queue_without_blocking_the_others() {
        let scratch = Scratch::new("fsx-fifo-cancel");
        let target = scratch.path().join("q.json");
        let options = fast_lock(30_000);
        let hits = Arc::new(AtomicUsize::new(0));
        let holder_done = Arc::new(Latch::default());
        let cancel = CancelToken::new();
        let inside = Arc::new(Latch::default());
        let holder = {
            let (target, options, holder_done, inside) = (
                target.clone(),
                options.clone(),
                holder_done.clone(),
                inside.clone(),
            );
            std::thread::spawn(move || {
                with_file_lock(&target, &CancelToken::new(), &options, || {
                    inside.set();
                    holder_done.wait();
                })
                .expect("holder");
            })
        };
        inside.wait();
        let waiter = {
            let (target, options, cancel, hits) = (
                target.clone(),
                options.clone(),
                cancel.clone(),
                hits.clone(),
            );
            std::thread::spawn(move || {
                let result = with_file_lock(&target, &cancel, &options, || {
                    hits.fetch_add(1, Ordering::SeqCst);
                });
                assert!(result.expect_err("cancelled while queued").is_cancelled());
            })
        };
        let started = Instant::now();
        while relock(&queue_registry().0)
            .queues
            .get(&target)
            .map_or(0, VecDeque::len)
            < 2
        {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
        cancel.cancel(CancelReason::User);
        waiter.join().expect("waiter");
        holder_done.set();
        holder.join().expect("holder");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        with_file_lock(&target, &CancelToken::new(), &options, || ())
            .expect("queue is usable again");
    }

    /// A one-shot flag for the tests (the real one lives in `zc-rt`, which another lane writes).
    #[derive(Default)]
    struct Latch {
        flag: Mutex<bool>,
        changed: Condvar,
    }

    impl Latch {
        fn set(&self) {
            *relock(&self.flag) = true;
            self.changed.notify_all();
        }

        fn wait(&self) {
            let mut flag = relock(&self.flag);
            while !*flag {
                flag = self
                    .changed
                    .wait(flag)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        }
    }
}
