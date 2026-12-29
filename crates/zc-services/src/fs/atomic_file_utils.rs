//! Port of `packages/services/src/fs/atomicFileUtils.ts` (188 lines): a file is replaced through a
//! temporary file beside it and a rename, under the file's lock.
//!
//! A rename within one file system is atomic, so a reader never sees half a file. A caller that
//! reads, merges and writes holds [`with_atomic_file_lock`] around all three and gives the write
//! `use_file_lock: Some(false)`.
//!
//! WHAT STANDS ON THE DISK WHEN A WRITE IS CUT. Before the rename the old file, whole; after it the
//! new file, whole; never a mix and never an empty file. An error, a cancel and a panic remove the
//! temporary file and free the lock. A killed process can leave two things:
//! - `<name>.<pid>.<ms>.<12 of 0-9a-f>.tmp`: the next write to the same target deletes it once it is
//!   60,000 ms old;
//! - `<name>.lock`: the next waiter takes it over when its owner's process is gone, or after 100 ms
//!   when it names no owner (crates/zc-libs/src/fsx.rs, which holds the one lock of the port).
//!
//! RECORDED DEVIATIONS, each beside the original's way, which the rows show:
//! - THE FLUSH. The temporary file is flushed before the rename and the directory after it. The
//!   original flushes nothing: after a power cut the rename can be on the disk before the content,
//!   and a user's file comes back empty or short. The cost is two flushes for each write; whoever
//!   ports a caller that writes many times a second names it. A directory that cannot be flushed is
//!   passed over: the new file stands already.
//! - THE TARGET'S PERMISSION BITS. Where the target exists, the temporary file is made with no more
//!   than the owner's own bits of it and gets the target's exact bits before any content, so it is
//!   at no moment readable more widely. The original gives every new file 0666 less the umask, which
//!   opens a file that was 0600. Where no target exists the original's bits stand. The set-id and
//!   sticky bits are not carried over. Bits that cannot be read refuse the write.
//! - A `run_rename` THAT RETURNS WELL WITHOUT A RENAME is [`AtomicFileError::NotRenamed`], with the
//!   old file in place. The original answers success and leaves the temporary file.
//! - THE SWEEP takes only names of a form that a writer makes; the original takes every
//!   `<name>.*.tmp` (`zc_libs::fsx::cleanup_stale_temp_files` lists the forms).
//!
//! AS IN THE ORIGINAL:
//! - A target that is a LINK is itself replaced by a plain file; the file it pointed to keeps the
//!   old content. A writer through the link and one through the real path hold different locks. The
//!   bits carried over are those of the file the link points to.
//! - Owner and hard links of the target are not kept.
//! - What another program writes between the start and the rename is overwritten: the lock binds only
//!   those who take it, and `before_rename` is the caller's chance to look.
//! - A rename that is refused with EPERM, EBUSY or EACCES is tried again after 50, 100, 200, 400,
//!   800, 1,600 and 3,200 ms, on Linux too: a permission that is really missing costs 6,350 ms before
//!   its error. The token cuts that wait.
//! - A `run_rename` that renames twice gets ENOENT from the second rename, and with it the error of
//!   the whole write, while the new file stands.
//!
//! THE TOKEN is asked at the start, in both waits and before the temporary file is made. It is not
//! asked between `before_rename` and the first rename, because a caller begins its commit in that
//! hook (settingService.ts, line 202), nor after a rename that succeeded.
//!
//! THE HOOKS run on the caller's thread, with nothing held but the file's lock.
//! `before_rename` has one caller in the original (settingService.ts), `run_rename` has none.
//!
//! THE INJECTED FAULTS strike at the original's three places and are never tried again. They can
//! fire in the shipped program only when its environment holds `ZCODE_E2E_FS_FAULTS` and also
//! `ZCODE_ENV=test` or `ZCODE_E2E_FS_FAULTS_ALLOW=1`. NAMED: fs_fault_injection.rs reads those from
//! the process's own environment, at the first call.
//!
//! Other differences: the functions take a clock and a token; the temporary file must not exist yet
//! (the original would overwrite it); an error of the lock's release is passed over, where the
//! original's hides the error of the task (rows `release-refused`,
//! `lock-task-throws-release-refused`).
//!
//! THE SECOND WRITER OF THE PORT is `zc_libs::fsx::atomic_write_text`. It has no caller outside its
//! file; its short form `atomic_write` is called in crates/zc-adapters/src/fs/index.rs and
//! crates/zc-adapters/src/storage/workspace_hook_trust_store.rs. It flushes too, does not keep the
//! target's bits, and has neither hooks nor faults.
//!
//! NO DEBUG: [`AtomicWriteTextOptions`] holds hooks. [`AtomicFileError`] has one by hand that names
//! the step and the code and nothing of a hook's error. No error holds content of a file.
//!
//! Proven by lanes/t26/atomic_file_probe.out (50 rows) and atomic_file_more_probe.out (4 rows), node
//! 26.15.0; 24.14.0, which the original pins, is not measured. VOID are the rows `fault-mkdir`,
//! `fault-writeFile` and `fault-rename` of the first record: their rule named its operation in a
//! member that the original does not read, so it struck another one; the second record has them.

use std::error::Error;
use std::fmt;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value};
use zc_json::stringify::to_string_pretty;
use zc_libs::fsx::{
    self, DEFAULT_LOCK_MAX_WAIT_MS, DEFAULT_LOCK_OWNERLESS_GRACE_MS, DEFAULT_LOCK_RETRY_DELAYS_MS,
    DEFAULT_RENAME_RETRY_DELAYS_MS, DEFAULT_TEMP_FILE_STALE_MS, FileLock, FileLockOptions,
    FsxError, io_error_code, io_error_description,
};
use zc_libs::ids::random_hex;
use zc_libs::posix_path::{basename, dirname, join};
use zc_rt::{CancelReason, CancelToken, Clock};

use super::fs_fault_injection::{
    FsFaultCheckInput, FsFaultOperation, InjectedFsFaultError, maybe_throw_injected_fs_fault,
};

/// The error of a hook.
pub type HookError = Box<dyn Error + Send + Sync>;

/// A hook that runs just before the rename; its error keeps the old file.
pub type BeforeRename<'a> = Box<dyn FnOnce() -> Result<(), HookError> + 'a>;

/// A hook that runs the rename it is given.
pub type RunRename<'a> = Box<
    dyn FnOnce(&mut dyn FnMut() -> Result<(), AtomicFileError>) -> Result<(), AtomicFileError> + 'a,
>;

/// How a write goes; every member that is absent has the original's default.
#[derive(Default)]
pub struct AtomicWriteTextOptions<'a> {
    /// The pauses before a refused rename is tried again.
    pub rename_retry_delays_ms: Option<Vec<u64>>,
    /// The pauses between two attempts at the lock; the last one repeats.
    pub lock_retry_delays_ms: Option<Vec<u64>>,
    /// The age at which a lock that names no owner is taken over.
    pub lock_ownerless_grace_ms: Option<u64>,
    /// The longest wait for the lock.
    pub lock_max_wait_ms: Option<u64>,
    /// The age at which a temporary file that was left behind is deleted.
    pub temp_file_stale_ms: Option<u64>,
    /// `Some(false)`: the caller holds the lock already.
    pub use_file_lock: Option<bool>,
    /// Runs between the write of the temporary file and the rename.
    pub before_rename: Option<BeforeRename<'a>>,
    /// Runs in the place of the rename.
    pub run_rename: Option<RunRename<'a>>,
}

impl AtomicWriteTextOptions<'_> {
    fn lock_options(&self) -> FileLockOptions {
        FileLockOptions {
            retry_delays_ms: self
                .lock_retry_delays_ms
                .clone()
                .unwrap_or_else(|| DEFAULT_LOCK_RETRY_DELAYS_MS.to_vec()),
            ownerless_grace_ms: self
                .lock_ownerless_grace_ms
                .unwrap_or(DEFAULT_LOCK_OWNERLESS_GRACE_MS),
            max_wait_ms: self.lock_max_wait_ms.unwrap_or(DEFAULT_LOCK_MAX_WAIT_MS),
        }
    }
}

/// The step of a write that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtomicWriteStep {
    /// The directory of the target is made.
    MakeDirectory,
    /// The permission bits of the target are read.
    ReadTargetBits,
    /// The temporary file is made.
    OpenTemp,
    /// The temporary file gets the target's bits.
    SetTempBits,
    /// The temporary file is filled.
    WriteTemp,
    /// The temporary file is flushed.
    FlushTemp,
    /// The hook before the rename.
    BeforeRename,
    /// The rename.
    Rename,
}

impl AtomicWriteStep {
    /// The name of the system's call, as node writes it.
    fn syscall(self) -> &'static str {
        match self {
            AtomicWriteStep::MakeDirectory => "mkdir",
            AtomicWriteStep::ReadTargetBits => "stat",
            AtomicWriteStep::OpenTemp => "open",
            AtomicWriteStep::SetTempBits => "fchmod",
            AtomicWriteStep::WriteTemp => "write",
            AtomicWriteStep::FlushTemp => "fsync",
            AtomicWriteStep::BeforeRename | AtomicWriteStep::Rename => "rename",
        }
    }
}

/// Why a file was not written, or not locked.
pub enum AtomicFileError {
    /// The token fired; the old file stands.
    Cancelled(CancelReason),
    /// The lock was not taken.
    Lock(FsxError),
    /// An injected fault struck, or its rules were refused.
    Fault {
        /// The step.
        step: AtomicWriteStep,
        /// The error of fs_fault_injection.rs.
        error: Box<dyn Error + Send + Sync>,
    },
    /// The system refused a step.
    System {
        /// The step.
        step: AtomicWriteStep,
        /// The path of the step.
        path: String,
        /// The target of a rename.
        to: Option<String>,
        /// The error.
        error: io::Error,
    },
    /// A hook failed.
    Hook {
        /// The step.
        step: AtomicWriteStep,
        /// The hook's own error.
        error: HookError,
    },
    /// `run_rename` returned well and no rename had succeeded; the old file stands.
    NotRenamed {
        /// The target.
        path: String,
    },
}

impl AtomicFileError {
    /// The original's `error.code`.
    pub fn code(&self) -> Option<&str> {
        match self {
            AtomicFileError::Lock(error) => error.code(),
            AtomicFileError::System { error, .. } => io_error_code(error),
            AtomicFileError::Fault { error, .. } => error
                .downcast_ref::<InjectedFsFaultError>()
                .map(|fault| fault.code.as_str()),
            AtomicFileError::Cancelled(_)
            | AtomicFileError::Hook { .. }
            | AtomicFileError::NotRenamed { .. } => None,
        }
    }

    /// The step that failed; none for the lock and for a cancel.
    pub fn step(&self) -> Option<AtomicWriteStep> {
        match self {
            AtomicFileError::Fault { step, .. }
            | AtomicFileError::System { step, .. }
            | AtomicFileError::Hook { step, .. } => Some(*step),
            AtomicFileError::NotRenamed { .. } => Some(AtomicWriteStep::Rename),
            AtomicFileError::Cancelled(_) | AtomicFileError::Lock(_) => None,
        }
    }
}

impl fmt::Debug for AtomicFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            AtomicFileError::Cancelled(_) => "Cancelled",
            AtomicFileError::Lock(_) => "Lock",
            AtomicFileError::Fault { .. } => "Fault",
            AtomicFileError::System { .. } => "System",
            AtomicFileError::Hook { .. } => "Hook",
            AtomicFileError::NotRenamed { .. } => "NotRenamed",
        };
        f.debug_struct(kind)
            .field("step", &self.step())
            .field("code", &self.code())
            .finish_non_exhaustive()
    }
}

impl fmt::Display for AtomicFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AtomicFileError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            AtomicFileError::Lock(error) => write!(f, "{error}"),
            AtomicFileError::Fault { error, .. } | AtomicFileError::Hook { error, .. } => {
                write!(f, "{error}")
            }
            AtomicFileError::System {
                step,
                path,
                to,
                error,
            } => {
                match io_error_code(error) {
                    Some(code) => write!(f, "{code}: {}", io_error_description(code))?,
                    None => write!(f, "{error}")?,
                }
                write!(f, ", {} '{path}'", step.syscall())?;
                match to {
                    Some(to) => write!(f, " -> '{to}'"),
                    None => Ok(()),
                }
            }
            AtomicFileError::NotRenamed { path } => {
                write!(f, "the rename hook returned without a rename: '{path}'")
            }
        }
    }
}

impl Error for AtomicFileError {}

impl From<FsxError> for AtomicFileError {
    fn from(error: FsxError) -> Self {
        match error {
            FsxError::Cancelled(reason) => AtomicFileError::Cancelled(reason),
            other => AtomicFileError::Lock(other),
        }
    }
}

/// Whether the token has fired.
fn check(cancel: &CancelToken) -> Result<(), AtomicFileError> {
    cancel
        .check()
        .map_err(|error| AtomicFileError::from(FsxError::from(error)))
}

/// Runs `task` while the lock of `file_path` is held. The lock is free again on every way out, a
/// panic of the task included. Of `options` only the three members of the lock count.
pub fn with_atomic_file_lock<T, E: From<AtomicFileError>>(
    file_path: &str,
    task: impl FnOnce() -> Result<T, E>,
    options: &AtomicWriteTextOptions<'_>,
    clock: &dyn Clock,
    cancel: &CancelToken,
) -> Result<T, E> {
    let _lock =
        FileLock::acquire_with_clock(Path::new(file_path), cancel, &options.lock_options(), clock)
            .map_err(|error| E::from(AtomicFileError::from(error)))?;
    task()
}

/// The calls of a write, one method each, so that a test can note them and fail any of them.
trait Disk {
    fn fault(&self, operation: FsFaultOperation, path: &str) -> Result<(), HookError>;
    fn make_directory(&self, directory: &Path) -> io::Result<()>;
    fn sweep(&self, target: &Path, exclude: &Path, stale_ms: u64, now_ms: f64);
    fn target_mode(&self, target: &Path) -> io::Result<u32>;
    fn open_temp(&self, temp: &Path, mode: u32) -> io::Result<File>;
    fn set_mode(&self, temp: &File, mode: u32) -> io::Result<()>;
    fn write(&self, temp: &mut File, content: &[u8]) -> io::Result<()>;
    fn flush(&self, temp: &File) -> io::Result<()>;
    fn rename(&self, temp: &Path, target: &Path) -> io::Result<()>;
    fn flush_directory(&self, directory: &Path) -> io::Result<()>;
    fn remove_temp(&self, temp: &Path) -> io::Result<()>;
}

/// The disk itself.
struct RealDisk;

impl Disk for RealDisk {
    fn fault(&self, operation: FsFaultOperation, path: &str) -> Result<(), HookError> {
        maybe_throw_injected_fs_fault(&FsFaultCheckInput {
            operation,
            path: path.to_string(),
        })
    }

    fn make_directory(&self, directory: &Path) -> io::Result<()> {
        fs::create_dir_all(directory)
    }

    fn sweep(&self, target: &Path, exclude: &Path, stale_ms: u64, now_ms: f64) {
        fsx::cleanup_stale_temp_files(target, exclude, stale_ms, now_ms);
    }

    fn target_mode(&self, target: &Path) -> io::Result<u32> {
        fs::metadata(target).map(|meta| meta.permissions().mode())
    }

    fn open_temp(&self, temp: &Path, mode: u32) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(temp)
    }

    fn set_mode(&self, temp: &File, mode: u32) -> io::Result<()> {
        temp.set_permissions(Permissions::from_mode(mode))
    }

    fn write(&self, temp: &mut File, content: &[u8]) -> io::Result<()> {
        temp.write_all(content)
    }

    fn flush(&self, temp: &File) -> io::Result<()> {
        temp.sync_all()
    }

    fn rename(&self, temp: &Path, target: &Path) -> io::Result<()> {
        fs::rename(temp, target)
    }

    fn flush_directory(&self, directory: &Path) -> io::Result<()> {
        File::open(directory)?.sync_all()
    }

    fn remove_temp(&self, temp: &Path) -> io::Result<()> {
        fs::remove_file(temp)
    }
}

/// The temporary file that this write made. Dropped before a rename took it, it is deleted.
struct TempFile<'a> {
    disk: &'a dyn Disk,
    path: &'a str,
    renamed: bool,
}

impl TempFile<'_> {
    /// Renames the file over `target`, with the pauses of a refusal that may pass.
    fn rename_with_retry(
        &mut self,
        target: &str,
        directory: &str,
        retry_delays_ms: &[u64],
        clock: &dyn Clock,
        cancel: &CancelToken,
    ) -> Result<(), AtomicFileError> {
        let step = AtomicWriteStep::Rename;
        let mut delays = retry_delays_ms.iter();
        loop {
            self.disk
                .fault(FsFaultOperation::Rename, target)
                .map_err(|error| AtomicFileError::Fault { step, error })?;
            let error = match self.disk.rename(Path::new(self.path), Path::new(target)) {
                Ok(()) => {
                    self.renamed = true;
                    // The new file stands: a directory that cannot be flushed is no failed write.
                    let _ = self.disk.flush_directory(Path::new(directory));
                    return Ok(());
                }
                Err(error) => error,
            };
            let may_pass = matches!(io_error_code(&error), Some("EPERM" | "EBUSY" | "EACCES"));
            match delays.next() {
                Some(&delay) if may_pass => {
                    clock
                        .sleep(Duration::from_millis(delay), cancel)
                        .map_err(|error| AtomicFileError::from(FsxError::from(error)))?;
                }
                _ => {
                    return Err(AtomicFileError::System {
                        step,
                        path: self.path.to_string(),
                        to: Some(target.to_string()),
                        error,
                    });
                }
            }
        }
    }
}

impl Drop for TempFile<'_> {
    fn drop(&mut self) {
        if !self.renamed {
            // Best effort: what stays is deleted by a later write to the same target.
            let _ = self.disk.remove_temp(Path::new(self.path));
        }
    }
}

/// The permission bits of a mode.
const PERMISSION_BITS: u32 = 0o777;
/// The owner's own bits to read and write.
const OWNER_BITS: u32 = 0o600;
/// What a new file asks for, less the umask.
const NEW_FILE_BITS: u32 = 0o666;

fn write_on(
    disk: &dyn Disk,
    file_path: &str,
    content: &str,
    options: AtomicWriteTextOptions<'_>,
    clock: &dyn Clock,
    cancel: &CancelToken,
) -> Result<(), AtomicFileError> {
    let system = |step: AtomicWriteStep, path: &str, error: io::Error| AtomicFileError::System {
        step,
        path: path.to_string(),
        to: None,
        error,
    };
    let directory = dirname(file_path);
    let temp_path = join(&[
        &directory,
        &format!(
            "{}.{}.{}.{}.tmp",
            basename(file_path, None),
            std::process::id(),
            clock.wall_ms(),
            random_hex(6)
        ),
    ]);
    check(cancel)?;
    disk.fault(FsFaultOperation::Mkdir, &directory)
        .map_err(|error| AtomicFileError::Fault {
            step: AtomicWriteStep::MakeDirectory,
            error,
        })?;
    disk.make_directory(Path::new(&directory))
        .map_err(|error| system(AtomicWriteStep::MakeDirectory, &directory, error))?;
    let _lock = if options.use_file_lock == Some(false) {
        None
    } else {
        Some(FileLock::acquire_with_clock(
            Path::new(file_path),
            cancel,
            &options.lock_options(),
            clock,
        )?)
    };
    disk.sweep(
        Path::new(file_path),
        Path::new(&temp_path),
        options
            .temp_file_stale_ms
            .unwrap_or(DEFAULT_TEMP_FILE_STALE_MS),
        clock.wall_ms() as f64,
    );
    check(cancel)?;
    disk.fault(FsFaultOperation::WriteFile, &temp_path)
        .map_err(|error| AtomicFileError::Fault {
            step: AtomicWriteStep::WriteTemp,
            error,
        })?;
    let target_bits = match disk.target_mode(Path::new(file_path)) {
        Ok(mode) => Some(mode & PERMISSION_BITS),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(system(AtomicWriteStep::ReadTargetBits, file_path, error)),
    };
    let first_bits = target_bits.map_or(NEW_FILE_BITS, |bits| bits & OWNER_BITS);
    let mut file = disk
        .open_temp(Path::new(&temp_path), first_bits)
        .map_err(|error| system(AtomicWriteStep::OpenTemp, &temp_path, error))?;
    // From here on the temporary file is this write's own. It is dropped before the lock.
    let mut temp = TempFile {
        disk,
        path: &temp_path,
        renamed: false,
    };
    if let Some(bits) = target_bits {
        disk.set_mode(&file, bits)
            .map_err(|error| system(AtomicWriteStep::SetTempBits, &temp_path, error))?;
    }
    disk.write(&mut file, content.as_bytes())
        .map_err(|error| system(AtomicWriteStep::WriteTemp, &temp_path, error))?;
    disk.flush(&file)
        .map_err(|error| system(AtomicWriteStep::FlushTemp, &temp_path, error))?;
    drop(file);
    if let Some(before_rename) = options.before_rename {
        before_rename().map_err(|error| AtomicFileError::Hook {
            step: AtomicWriteStep::BeforeRename,
            error,
        })?;
    }
    let delays = options
        .rename_retry_delays_ms
        .unwrap_or_else(|| DEFAULT_RENAME_RETRY_DELAYS_MS.to_vec());
    let mut rename = || temp.rename_with_retry(file_path, &directory, &delays, clock, cancel);
    match options.run_rename {
        Some(run_rename) => run_rename(&mut rename)?,
        None => rename()?,
    }
    if temp.renamed {
        Ok(())
    } else {
        Err(AtomicFileError::NotRenamed {
            path: file_path.to_string(),
        })
    }
}

/// Replaces the text of `file_path`, making its directory first.
pub fn atomic_write_text(
    file_path: &str,
    content: &str,
    options: AtomicWriteTextOptions<'_>,
    clock: &dyn Clock,
    cancel: &CancelToken,
) -> Result<(), AtomicFileError> {
    write_on(&RealDisk, file_path, content, options, clock, cancel)
}

/// [`atomic_write_text`] with `JSON.stringify(data, null, 2)`.
pub fn atomic_write_json(
    file_path: &str,
    data: &Map<String, Value>,
    options: AtomicWriteTextOptions<'_>,
    clock: &dyn Clock,
    cancel: &CancelToken,
) -> Result<(), AtomicFileError> {
    let content = to_string_pretty(&Value::Object(data.clone()), 2);
    atomic_write_text(file_path, &content, options, clock, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;
    use std::sync::Mutex;
    use zc_rt::{FakeClock, RtResult, Scheduled, SystemClock};

    const OLD: &str = "the old text";
    const NEW: &str = "the new text";

    /// A directory beside the test executable, gone with the test.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::current_exe()
                .expect("the test executable")
                .with_file_name(format!("atomic-file-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).expect("made");
            Scratch(path)
        }

        /// A directory of its own for one case, with `a.json` in it if `bits` are given.
        fn case(&self, name: &str, bits: Option<u32>) -> PathBuf {
            let root = self.0.join(name);
            fs::create_dir(&root).expect("made");
            if let Some(bits) = bits {
                let target = root.join("a.json");
                fs::write(&target, OLD).expect("written");
                fs::set_permissions(&target, Permissions::from_mode(bits)).expect("bits set");
            }
            root
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// What stands in a directory: a name to its text and its bits; TEMP is the temporary file.
    type Tree = BTreeMap<String, (String, u32)>;

    fn tree(root: &Path) -> Tree {
        let own = format!("a.json.{}.", std::process::id());
        fs::read_dir(root)
            .expect("read")
            .map(|entry| {
                let entry = entry.expect("an entry");
                let name = entry.file_name().to_string_lossy().into_owned();
                let name = if name.starts_with(&own) {
                    "TEMP".to_string()
                } else {
                    name
                };
                let meta = fs::symlink_metadata(entry.path()).expect("its state");
                let text = if meta.is_file() {
                    fs::read_to_string(entry.path()).expect("its text")
                } else {
                    "no plain file".to_string()
                };
                (name, (text, meta.permissions().mode() & PERMISSION_BITS))
            })
            .collect()
    }

    fn only(name: &str, text: &str, bits: u32) -> Tree {
        Tree::from([(name.to_string(), (text.to_string(), bits))])
    }

    /// The real disk, with every call noted beside the tree that stands before it, and with the
    /// planned calls failing. A planned `write` leaves three bytes, as a full disk does.
    struct Recorder {
        root: PathBuf,
        calls: RefCell<Vec<(String, Tree)>>,
        plan: RefCell<Vec<(&'static str, i32)>>,
    }

    impl Recorder {
        fn new(root: &Path, plan: &[(&'static str, i32)]) -> Recorder {
            Recorder {
                root: root.to_path_buf(),
                calls: RefCell::new(Vec::new()),
                plan: RefCell::new(plan.to_vec()),
            }
        }

        fn note(&self, call: &str) -> io::Result<()> {
            self.calls
                .borrow_mut()
                .push((call.to_string(), tree(&self.root)));
            let mut plan = self.plan.borrow_mut();
            let kind = call.split(' ').next().unwrap_or(call);
            match plan.iter().position(|(planned, _)| *planned == kind) {
                Some(index) => Err(io::Error::from_raw_os_error(plan.remove(index).1)),
                None => Ok(()),
            }
        }

        fn names(&self) -> Vec<String> {
            let calls = self.calls.borrow();
            calls.iter().map(|(call, _)| call.clone()).collect()
        }

        fn before(&self, call: &str) -> Tree {
            let calls = self.calls.borrow();
            let noted = calls.iter().find(|(name, _)| name == call);
            noted.expect("the call was made").1.clone()
        }
    }

    impl Disk for Recorder {
        fn fault(&self, operation: FsFaultOperation, _path: &str) -> Result<(), HookError> {
            Ok(self.note(&format!("fault-{}", operation.as_str()))?)
        }

        fn make_directory(&self, directory: &Path) -> io::Result<()> {
            self.note("mkdir")?;
            RealDisk.make_directory(directory)
        }

        fn sweep(&self, target: &Path, exclude: &Path, stale_ms: u64, now_ms: f64) {
            self.note("sweep").expect("a sweep cannot fail");
            RealDisk.sweep(target, exclude, stale_ms, now_ms);
        }

        fn target_mode(&self, target: &Path) -> io::Result<u32> {
            self.note("stat")?;
            RealDisk.target_mode(target)
        }

        fn open_temp(&self, temp: &Path, mode: u32) -> io::Result<File> {
            self.note(&format!("open {mode:o}"))?;
            RealDisk.open_temp(temp, mode)
        }

        fn set_mode(&self, temp: &File, mode: u32) -> io::Result<()> {
            self.note(&format!("chmod {mode:o}"))?;
            RealDisk.set_mode(temp, mode)
        }

        fn write(&self, temp: &mut File, content: &[u8]) -> io::Result<()> {
            if let Err(error) = self.note("write") {
                RealDisk.write(temp, &content[..3])?;
                return Err(error);
            }
            RealDisk.write(temp, content)
        }

        fn flush(&self, temp: &File) -> io::Result<()> {
            self.note("flush")?;
            RealDisk.flush(temp)
        }

        fn rename(&self, temp: &Path, target: &Path) -> io::Result<()> {
            self.note("rename")?;
            RealDisk.rename(temp, target)
        }

        fn flush_directory(&self, directory: &Path) -> io::Result<()> {
            self.note("flush-directory")?;
            RealDisk.flush_directory(directory)
        }

        fn remove_temp(&self, temp: &Path) -> io::Result<()> {
            self.note("remove")?;
            RealDisk.remove_temp(temp)
        }
    }

    /// A clock that moves by itself: each sleep is noted, the test's step runs, time jumps on.
    struct PacedClock<'a> {
        inner: FakeClock,
        pauses: Mutex<Vec<u64>>,
        at_pause: Box<dyn Fn(usize) + Send + Sync + 'a>,
    }

    impl<'a> PacedClock<'a> {
        fn new(at_pause: impl Fn(usize) + Send + Sync + 'a) -> Self {
            PacedClock {
                inner: FakeClock::new(SystemClock::new().wall_ms()),
                pauses: Mutex::new(Vec::new()),
                at_pause: Box::new(at_pause),
            }
        }

        fn pauses(&self) -> Vec<u64> {
            self.pauses.lock().expect("the pauses").clone()
        }
    }

    impl Clock for PacedClock<'_> {
        fn now_ms(&self) -> u64 {
            self.inner.now_ms()
        }

        fn wall_ms(&self) -> i64 {
            self.inner.wall_ms()
        }

        fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()> {
            let count = {
                let mut pauses = self.pauses.lock().expect("the pauses");
                pauses.push(duration.as_millis() as u64);
                pauses.len()
            };
            (self.at_pause)(count);
            self.inner.advance(duration);
            cancel.check()
        }

        fn schedule(&self, after: Duration, task: Box<dyn FnOnce() + Send>) -> Scheduled {
            self.inner.schedule(after, task)
        }
    }

    fn write(disk: &Recorder, options: AtomicWriteTextOptions<'_>) -> Result<(), AtomicFileError> {
        let target = disk.root.join("a.json").to_string_lossy().into_owned();
        let clock = PacedClock::new(|_| {});
        write_on(disk, &target, NEW, options, &clock, &CancelToken::new())
    }

    #[test]
    fn a_write_flushes_the_file_before_the_rename_and_the_directory_after_it() {
        let scratch = Scratch::new("order");
        let root = scratch.case("one", Some(0o640));
        let disk = Recorder::new(&root, &[]);
        assert!(write(&disk, AtomicWriteTextOptions::default()).is_ok());
        assert_eq!(
            disk.names(),
            [
                "fault-mkdir",
                "mkdir",
                "sweep",
                "fault-writeFile",
                "stat",
                "open 600",
                "chmod 640",
                "write",
                "flush",
                "fault-rename",
                "rename",
                "flush-directory",
            ]
        );
        // A process killed before a call leaves the tree that stands before it.
        let calls = disk.calls.borrow();
        for (call, before) in calls.iter() {
            let text = if call == "flush-directory" { NEW } else { OLD };
            assert_eq!(before["a.json"], (text.to_string(), 0o640), "{call}");
        }
        assert_eq!(disk.before("chmod 640")["TEMP"], (String::new(), 0o600));
        assert_eq!(disk.before("write")["TEMP"], (String::new(), 0o640));
        assert_eq!(disk.before("rename")["TEMP"], (NEW.to_string(), 0o640));
        assert!(disk.before("sweep").contains_key("a.json.lock"));
        assert!(disk.before("flush-directory").contains_key("a.json.lock"));
        assert_eq!(tree(&root), only("a.json", NEW, 0o640));
    }

    #[test]
    fn a_failure_at_any_step_leaves_the_old_file_alone_and_names_the_step() {
        let scratch = Scratch::new("failures");
        let cases = [
            (
                "mkdir",
                libc_code::EACCES,
                AtomicWriteStep::MakeDirectory,
                "EACCES",
            ),
            (
                "stat",
                libc_code::ELOOP,
                AtomicWriteStep::ReadTargetBits,
                "ELOOP",
            ),
            (
                "open",
                libc_code::ENOSPC,
                AtomicWriteStep::OpenTemp,
                "ENOSPC",
            ),
            (
                "chmod",
                libc_code::EPERM,
                AtomicWriteStep::SetTempBits,
                "EPERM",
            ),
            (
                "write",
                libc_code::ENOSPC,
                AtomicWriteStep::WriteTemp,
                "ENOSPC",
            ),
            (
                "flush",
                libc_code::ENOSPC,
                AtomicWriteStep::FlushTemp,
                "ENOSPC",
            ),
            ("rename", libc_code::EXDEV, AtomicWriteStep::Rename, "EXDEV"),
        ];
        for (call, errno, step, code) in cases {
            let root = scratch.case(call, Some(0o640));
            let disk = Recorder::new(&root, &[(call, errno)]);
            let error = write(&disk, AtomicWriteTextOptions::default()).expect_err(call);
            assert_eq!(
                (error.step(), error.code()),
                (Some(step), Some(code)),
                "{call}"
            );
            assert_eq!(tree(&root), only("a.json", OLD, 0o640), "{call}");
        }
        for (call, step) in [
            ("fault-mkdir", AtomicWriteStep::MakeDirectory),
            ("fault-writeFile", AtomicWriteStep::WriteTemp),
            ("fault-rename", AtomicWriteStep::Rename),
        ] {
            let root = scratch.case(call, Some(0o640));
            let disk = Recorder::new(&root, &[(call, libc_code::EPERM)]);
            let error = write(&disk, AtomicWriteTextOptions::default()).expect_err(call);
            assert!(matches!(error, AtomicFileError::Fault { .. }), "{call}");
            assert_eq!(error.step(), Some(step), "{call}");
            assert_eq!(tree(&root), only("a.json", OLD, 0o640), "{call}");
        }
    }

    #[test]
    fn what_fails_behind_the_outcome_does_not_change_it() {
        let scratch = Scratch::new("behind");
        let root = scratch.case("directory", Some(0o640));
        let disk = Recorder::new(&root, &[("flush-directory", libc_code::EACCES)]);
        assert!(write(&disk, AtomicWriteTextOptions::default()).is_ok());
        assert_eq!(tree(&root), only("a.json", NEW, 0o640));

        let root = scratch.case("remove", Some(0o640));
        let plan = [("write", libc_code::ENOSPC), ("remove", libc_code::EACCES)];
        let disk = Recorder::new(&root, &plan);
        let error = write(&disk, AtomicWriteTextOptions::default()).expect_err("a full disk");
        assert_eq!(error.code(), Some("ENOSPC"));
        let mut left = only("a.json", OLD, 0o640);
        left.insert("TEMP".to_string(), (NEW[..3].to_string(), 0o640));
        assert_eq!(tree(&root), left);
    }

    #[test]
    fn the_temporary_file_is_never_open_wider_than_the_target() {
        let scratch = Scratch::new("bits");
        for bits in [0o600, 0o400, 0o444, 0o640, 0o660, 0o666, 0o777] {
            let root = scratch.case(&format!("{bits:o}"), Some(bits));
            let disk = Recorder::new(&root, &[]);
            assert!(
                write(&disk, AtomicWriteTextOptions::default()).is_ok(),
                "{bits:o}"
            );
            for (call, before) in disk.calls.borrow().iter() {
                let wider = before.get("TEMP").map_or(0, |(_, mode)| mode & !bits);
                assert_eq!(wider, 0, "{bits:o} before {call}");
            }
            assert_eq!(tree(&root), only("a.json", NEW, bits), "{bits:o}");
        }
        let root = scratch.case("new", None);
        fs::write(root.join("plain"), "").expect("written");
        let plain = tree(&root)["plain"].1;
        let disk = Recorder::new(&root, &[]);
        assert!(write(&disk, AtomicWriteTextOptions::default()).is_ok());
        assert_eq!(tree(&root)["a.json"], (NEW.to_string(), plain));
    }

    #[test]
    fn a_panic_of_the_task_or_of_a_hook_leaves_no_lock_and_no_temporary_file() {
        let scratch = Scratch::new("panics");
        for case in ["task", "before-rename", "run-rename"] {
            let root = scratch.case(case, Some(0o640));
            let target = root.join("a.json").to_string_lossy().into_owned();
            let disk = Recorder::new(&root, &[]);
            let seen = RefCell::new(Tree::new());
            let stop = || -> ! {
                *seen.borrow_mut() = tree(&root);
                std::panic::resume_unwind(Box::new(case))
            };
            let ended = catch_unwind(AssertUnwindSafe(|| {
                let mut options = AtomicWriteTextOptions::default();
                match case {
                    "task" => {
                        return with_atomic_file_lock(
                            &target,
                            || -> Result<(), AtomicFileError> { stop() },
                            &options,
                            &PacedClock::new(|_| {}),
                            &CancelToken::new(),
                        );
                    }
                    "before-rename" => options.before_rename = Some(Box::new(|| stop())),
                    _ => options.run_rename = Some(Box::new(|_| stop())),
                }
                write(&disk, options)
            }));
            assert!(ended.is_err(), "{case} panics");
            assert!(
                seen.borrow().contains_key("a.json.lock"),
                "{case} is locked"
            );
            assert_eq!(seen.borrow().contains_key("TEMP"), case != "task", "{case}");
            assert_eq!(tree(&root), only("a.json", OLD, 0o640), "{case}");
        }
    }

    #[test]
    fn a_rename_hook_that_does_not_rename_is_an_error() {
        let scratch = Scratch::new("hook");
        let run = |name: &str, plan: &[(&'static str, i32)], hook: RunRename<'_>| {
            let root = scratch.case(name, Some(0o640));
            let disk = Recorder::new(&root, plan);
            let options = AtomicWriteTextOptions {
                run_rename: Some(hook),
                ..AtomicWriteTextOptions::default()
            };
            let result = write(&disk, options);
            (result, tree(&root))
        };
        let (result, after) = run("never", &[], Box::new(|_| Ok(())));
        let error = result.expect_err("no rename");
        assert!(matches!(error, AtomicFileError::NotRenamed { .. }));
        assert_eq!(error.step(), Some(AtomicWriteStep::Rename));
        assert_eq!(after, only("a.json", OLD, 0o640));

        let hides = Box::new(|rename: &mut dyn FnMut() -> Result<(), AtomicFileError>| {
            let _ = rename();
            Ok(())
        });
        let (result, after) = run("hides", &[("rename", libc_code::EXDEV)], hides);
        let error = result.expect_err("a rename that failed");
        assert!(matches!(error, AtomicFileError::NotRenamed { .. }));
        assert_eq!(after, only("a.json", OLD, 0o640));

        let twice = Box::new(|rename: &mut dyn FnMut() -> Result<(), AtomicFileError>| {
            rename()?;
            rename()
        });
        let (result, after) = run("twice", &[], twice);
        assert_eq!(result.expect_err("nothing left").code(), Some("ENOENT"));
        assert_eq!(after, only("a.json", NEW, 0o640));
    }

    /// The rows of a record of lanes/t26.
    fn rows(file: &str) -> Vec<Value> {
        let path = format!("{}/../../lanes/t26/{file}", env!("CARGO_MANIFEST_DIR"));
        fs::read_to_string(path)
            .expect("the record")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row"))
            .collect()
    }

    fn text<'a>(value: &'a Value, member: &str) -> &'a str {
        value[member].as_str().expect("a text")
    }

    fn numbers(value: &Value) -> Option<Vec<u64>> {
        let list = value.as_array()?;
        Some(
            list.iter()
                .map(|it| it.as_u64().expect("a number"))
                .collect(),
        )
    }

    /// The options of a row, without its hooks.
    fn options_of(row: &Value) -> AtomicWriteTextOptions<'static> {
        let given = &row["options"];
        AtomicWriteTextOptions {
            rename_retry_delays_ms: numbers(&given["renameRetryDelaysMs"]),
            lock_retry_delays_ms: numbers(&given["lockRetryDelaysMs"]),
            lock_ownerless_grace_ms: given["lockOwnerlessGraceMs"].as_u64(),
            lock_max_wait_ms: given["lockMaxWaitMs"].as_u64(),
            temp_file_stale_ms: given["tempFileStaleMs"].as_u64(),
            use_file_lock: given["useFileLock"].as_bool(),
            ..AtomicWriteTextOptions::default()
        }
    }

    /// The arguments behind the path of the row's `lock` call are the options that the port makes.
    fn assert_lock_numbers(row: &Value, options: &AtomicWriteTextOptions<'_>) {
        let calls = row["calls"].as_array().expect("calls");
        let lock = calls.iter().find(|call| call["call"] == "lock");
        let none = options.use_file_lock == Some(false) || !row["fail"]["mkdir"].is_null();
        assert_eq!(lock.is_none(), none);
        if let Some(lock) = lock {
            let made = options.lock_options();
            assert_eq!(numbers(&lock["args"][1]), Some(made.retry_delays_ms));
            assert_eq!(lock["args"][2].as_u64(), Some(made.ownerless_grace_ms));
            assert_eq!(lock["args"][3].as_u64(), Some(made.max_wait_ms));
        }
    }

    /// The names and texts that a row's tree holds at its top.
    fn texts_of(tree: &Value) -> BTreeMap<String, String> {
        let entries = tree.as_object().expect("a tree");
        entries
            .iter()
            .map(|(name, entry)| {
                let text = entry["text"].as_str().unwrap_or("no plain file");
                (name.replace("a.json.TEMP", "TEMP"), text.to_string())
            })
            .collect()
    }

    fn texts(root: &Path) -> BTreeMap<String, String> {
        tree(root)
            .into_iter()
            .map(|(name, (text, _))| (name, text))
            .collect()
    }

    fn build(root: &Path, before: &Value) {
        for (name, entry) in before.as_object().expect("a tree") {
            let path = root.join(name);
            if let Some(link) = entry["link"].as_str() {
                let end = link.rsplit('/').next().expect("a name");
                std::os::unix::fs::symlink(root.join(end), path).expect("linked");
            } else if entry["dir"].is_null() {
                fs::write(path, text(entry, "text")).expect("written");
            } else {
                fs::create_dir(path).expect("made");
            }
        }
    }

    /// The failures that a row plans, by the recorder's names.
    fn plan_of(fail: &Value) -> Vec<(&'static str, i32)> {
        let mut plan = Vec::new();
        for (call, codes) in fail.as_object().expect("a plan") {
            let call = match call.as_str() {
                "mkdir" => "mkdir",
                "writeFile" => "write",
                "rename" => "rename",
                "rm" => "remove",
                other => panic!("no such call: {other}"),
            };
            let codes = match codes {
                Value::Array(codes) => codes.clone(),
                // Planned as one code: it fails at every attempt.
                code => vec![code.clone(); 10],
            };
            for code in codes {
                let errno = match code.as_str().expect("a code") {
                    "EPERM" => libc_code::EPERM,
                    "ENOENT" => libc_code::ENOENT,
                    "EACCES" => libc_code::EACCES,
                    "EBUSY" => libc_code::EBUSY,
                    "EXDEV" => libc_code::EXDEV,
                    "ENOSPC" | "HALF" => libc_code::ENOSPC,
                    other => panic!("no such code: {other}"),
                };
                plan.push((call, errno));
            }
        }
        plan
    }

    /// The rows whose way the port leaves, or whose planned failure has no place in the port. Each
    /// is named in the header or has a test of its own.
    const NOT_COMPARED: [&str; 13] = [
        "fault-mkdir",
        "fault-writeFile",
        "fault-rename",
        "run-rename-never",
        "lock-refused",
        "readdir-refused",
        "release-refused",
        "rename-and-release-refused",
        "sweep",
        "sweep-limit-zero",
        "sweep-stat-refused",
        "sweep-rm-refused",
        "fresh",
    ];

    #[test]
    fn a_write_goes_as_the_rows_of_the_original_say() {
        let scratch = Scratch::new("rows");
        let hook_error = || -> HookError { "planted".into() };
        let mut compared = 0;
        for row in rows("atomic_file_probe.out") {
            if row["kind"] != "write" || NOT_COMPARED.contains(&text(&row, "name")) {
                continue;
            }
            compared += 1;
            let name = text(&row, "name");
            let root = scratch.case(name, None);
            build(&root, &row["before"]);
            let disk = Recorder::new(&root, &plan_of(&row["fail"]));
            let mut options = options_of(&row);
            assert_lock_numbers(&row, &options);
            let before = row["hooks"]["beforeRename"].as_str();
            let instead = row["hooks"]["runRename"].as_str();
            if let Some(how) = before {
                let (disk, root) = (&disk, &root);
                options.before_rename = Some(Box::new(move || {
                    disk.note("beforeRename")?;
                    match how {
                        "throws" => return Err(hook_error()),
                        "changes" => fs::write(root.join("a.json"), "of another program")?,
                        _ => {}
                    }
                    Ok(())
                }));
            }
            if let Some(how) = instead {
                let disk = &disk;
                options.run_rename = Some(Box::new(move |rename| {
                    let fails = || AtomicFileError::Hook {
                        step: AtomicWriteStep::Rename,
                        error: hook_error(),
                    };
                    disk.note("runRename").map_err(|_| fails())?;
                    if how == "throws-before" {
                        return Err(fails());
                    }
                    rename()?;
                    match how {
                        "twice" => rename(),
                        "throws-after" => Err(fails()),
                        _ => Ok(()),
                    }
                }));
            }
            let content = match row["json"].as_object() {
                Some(data) => to_string_pretty(&Value::Object(data.clone()), 2),
                None => text(&row, "content").to_string(),
            };
            let target = root.join("a.json").to_string_lossy().into_owned();
            let clock = PacedClock::new(|_| {});
            let result = write_on(
                &disk,
                &target,
                &content,
                options,
                &clock,
                &CancelToken::new(),
            );

            // `rm` is not compared: the port does not delete a file that a rename took.
            let calls = row["calls"].as_array().expect("calls");
            let wanted: Vec<&str> = calls
                .iter()
                .map(|call| text(call, "call"))
                .filter(|call| {
                    ["mkdir", "writeFile", "beforeRename", "runRename", "rename"].contains(call)
                })
                .collect();
            let made: Vec<String> = disk
                .names()
                .into_iter()
                .filter_map(|call| match call.as_str() {
                    "write" => Some("writeFile".to_string()),
                    "mkdir" | "beforeRename" | "runRename" | "rename" => Some(call),
                    _ => None,
                })
                .collect();
            assert_eq!(made, wanted, "{name}");
            let pauses: Vec<u64> = calls
                .iter()
                .filter(|call| call["call"] == "sleep")
                .map(|call| call["args"][0].as_u64().expect("a pause"))
                .collect();
            assert_eq!(clock.pauses(), pauses, "{name}");
            assert_eq!(texts(&root), texts_of(&row["after"]), "{name}");

            let wanted = &row["answer"]["error"];
            match result {
                Ok(()) => assert!(wanted.is_null(), "{name}"),
                Err(AtomicFileError::Hook { .. }) => assert_eq!(wanted["code"], "EHOOK", "{name}"),
                Err(error) => {
                    assert_eq!(error.code(), wanted["code"].as_str(), "{name}");
                    if !text(wanted, "message").contains("planted") {
                        let AtomicFileError::System { path, .. } = &error else {
                            panic!("{name} is an error of the system");
                        };
                        let message = error
                            .to_string()
                            .replace(path.as_str(), &format!("SCRATCH/{name}/a.json.TEMP"))
                            .replace(&*root.to_string_lossy(), &format!("SCRATCH/{name}"));
                        assert_eq!(message, text(wanted, "message"), "{name}");
                    }
                }
            }
        }
        assert_eq!(compared, 44 - NOT_COMPARED.len());
    }

    #[test]
    fn an_injected_fault_ends_the_write_where_the_rows_say() {
        let scratch = Scratch::new("faults");
        let mut compared = 0;
        for row in rows("atomic_file_more_probe.out") {
            if row["kind"] != "write" {
                continue;
            }
            compared += 1;
            let name = text(&row, "name");
            let call = ["fault-mkdir", "fault-writeFile", "fault-rename"]
                .into_iter()
                .find(|call| *call == name)
                .expect("a fault");
            let root = scratch.case(name, None);
            build(&root, &row["before"]);
            let disk = Recorder::new(&root, &[(call, libc_code::EPERM)]);
            assert!(
                write(&disk, AtomicWriteTextOptions::default()).is_err(),
                "{name}"
            );
            let calls = row["calls"].as_array().expect("calls");
            for (original, port) in [
                ("mkdir", "mkdir"),
                ("writeFile", "write"),
                ("rename", "rename"),
            ] {
                let wanted = calls.iter().any(|call| call["call"] == original);
                assert_eq!(
                    disk.names().iter().any(|it| it == port),
                    wanted,
                    "{name}: {port}"
                );
            }
            assert_eq!(texts(&root), texts_of(&row["after"]), "{name}");
        }
        assert_eq!(compared, 3);
    }

    #[test]
    fn a_missing_directory_is_made_and_json_is_written_as_the_original_writes_it() {
        let scratch = Scratch::new("real");
        let mut compared = 0;
        for row in rows("atomic_file_probe.out") {
            let Some(data) = row["json"].as_object() else {
                continue;
            };
            compared += 1;
            let target = scratch.0.join(text(&row, "name")).join("deep/er/a.json");
            let path = target.to_string_lossy();
            let clock = PacedClock::new(|_| {});
            let options = AtomicWriteTextOptions::default();
            let result = atomic_write_json(&path, data, options, &clock, &CancelToken::new());
            assert!(result.is_ok());
            let wanted = text(&row["after"]["a.json"], "text");
            assert_eq!(fs::read_to_string(&target).expect("the file"), wanted);
        }
        assert_eq!(compared, 2);
    }

    #[test]
    fn the_sweep_takes_the_old_files_of_a_writer_and_none_of_the_user() {
        let scratch = Scratch::new("sweep");
        let of_a_writer = "a.json.12.345.0123456789ab.tmp";
        let of_a_young_one = "a.json.12.346.0123456789ab.tmp";
        let of_the_user = "a.json.mine.tmp";
        let rows = rows("atomic_file_probe.out");
        for (case, stale_ms) in [("sweep", None), ("sweep-limit-zero", Some(0))] {
            let root = scratch.case(case, Some(0o640));
            let disk = Recorder::new(&root, &[]);
            let clock = PacedClock::new(|_| {});
            for (name, age) in [
                (of_a_writer, 60_000),
                (of_a_young_one, 59_000),
                (of_the_user, 90_000),
            ] {
                let at = u64::try_from(clock.wall_ms() - age).expect("after the epoch");
                let file = File::create(root.join(name)).expect("made");
                file.set_modified(std::time::UNIX_EPOCH + Duration::from_millis(at))
                    .expect("its time");
            }
            let options = AtomicWriteTextOptions {
                temp_file_stale_ms: stale_ms,
                ..AtomicWriteTextOptions::default()
            };
            let target = root.join("a.json").to_string_lossy().into_owned();
            let result = write_on(&disk, &target, NEW, options, &clock, &CancelToken::new());
            assert!(result.is_ok());
            let row = rows.iter().find(|row| row["name"] == case).expect("a row");
            let left = tree(&root);
            for name in [of_a_writer, of_a_young_one] {
                let wanted = !row["after"][name].is_null();
                assert_eq!(left.contains_key(name), wanted, "{case}: {name}");
            }
            assert!(row["after"][of_the_user].is_null(), "the original takes it");
            assert!(left.contains_key(of_the_user), "{case}: the port does not");
        }
    }

    #[test]
    fn a_task_runs_under_the_lock_and_its_answer_is_the_answer() {
        let scratch = Scratch::new("lock");
        let mut compared = 0;
        for row in rows("atomic_file_probe.out") {
            if row["kind"] != "lock" || !row["fail"].as_object().expect("a plan").is_empty() {
                continue;
            }
            compared += 1;
            let name = text(&row, "name");
            let options = options_of(&row);
            assert_lock_numbers(&row, &options);
            let root = scratch.case(name, Some(0o640));
            let target = root.join("a.json").to_string_lossy().into_owned();
            let throws = row["how"] == "throws";
            let answer = with_atomic_file_lock(
                &target,
                || {
                    assert!(tree(&root).contains_key("a.json.lock"), "{name}");
                    if throws {
                        return Err(AtomicFileError::Hook {
                            step: AtomicWriteStep::Rename,
                            error: "of the task".into(),
                        });
                    }
                    Ok("done")
                },
                &options,
                &PacedClock::new(|_| {}),
                &CancelToken::new(),
            );
            assert_eq!(answer.ok(), row["answer"]["value"].as_str(), "{name}");
            assert_eq!(tree(&root), only("a.json", OLD, 0o640), "{name}");
        }
        assert_eq!(compared, 3);
    }

    #[test]
    fn a_token_cuts_the_waits_and_never_a_write_that_stands() {
        let scratch = Scratch::new("token");
        let none = PacedClock::new(|_| {});
        let run = |name: &str,
                   plan: &[(&'static str, i32)],
                   options: AtomicWriteTextOptions<'_>,
                   clock: &dyn Clock,
                   cancel: &CancelToken| {
            let root = scratch.case(name, Some(0o640));
            let disk = Recorder::new(&root, plan);
            let target = root.join("a.json").to_string_lossy().into_owned();
            let result = write_on(&disk, &target, NEW, options, clock, cancel);
            (result, disk.names(), tree(&root))
        };
        let stopped = |result: Result<(), AtomicFileError>| {
            matches!(result, Err(AtomicFileError::Cancelled(_)))
        };
        let old = only("a.json", OLD, 0o640);

        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::Shutdown);
        let options = AtomicWriteTextOptions::default();
        let (result, calls, after) = run("before", &[], options, &none, &cancel);
        assert!(stopped(result), "a token that fired before");
        assert!(calls.is_empty(), "nothing is touched");
        assert_eq!(after, old);

        let cancel = CancelToken::new();
        let clock = PacedClock::new(|pause| {
            if pause == 2 {
                cancel.cancel(CancelReason::Shutdown);
            }
        });
        let options = AtomicWriteTextOptions::default();
        let plan = [("rename", libc_code::EPERM); 3];
        let (result, _, after) = run("in-a-pause", &plan, options, &clock, &cancel);
        assert!(stopped(result), "a token in a pause of the rename");
        assert_eq!(clock.pauses(), [50, 100]);
        assert_eq!(after, old);

        let cancel = CancelToken::new();
        let options = AtomicWriteTextOptions {
            before_rename: Some(Box::new(|| {
                cancel.cancel(CancelReason::Shutdown);
                Ok(())
            })),
            ..AtomicWriteTextOptions::default()
        };
        let (result, _, after) = run("in-the-hook", &[], options, &none, &cancel);
        assert!(result.is_ok(), "a commit that began is not cut");
        assert_eq!(after, only("a.json", NEW, 0o640));

        let cancel = CancelToken::new();
        let clock = PacedClock::new(|_| {
            cancel.cancel(CancelReason::Shutdown);
        });
        let root = scratch.case("in-the-lock", Some(0o640));
        let target = root.join("a.json").to_string_lossy().into_owned();
        let held = FileLock::acquire_with_clock(
            Path::new(&target),
            &CancelToken::new(),
            &FileLockOptions::default(),
            &none,
        );
        let disk = Recorder::new(&root, &[]);
        let options = AtomicWriteTextOptions::default();
        let result = write_on(&disk, &target, NEW, options, &clock, &cancel);
        assert!(stopped(result), "a token in the wait for the lock");
        assert_eq!(clock.pauses(), [25]);
        assert!(
            tree(&root).contains_key("a.json.lock"),
            "the holder keeps its lock"
        );
        drop(held);
        assert_eq!(tree(&root), old);
    }

    #[test]
    fn the_debug_text_shows_the_step_and_the_code_alone() {
        let hook = AtomicFileError::Hook {
            step: AtomicWriteStep::BeforeRename,
            error: "a text of the hook".into(),
        };
        assert_eq!(
            format!("{hook:?}"),
            "Hook { step: Some(BeforeRename), code: None, .. }"
        );
        let fault = AtomicFileError::Fault {
            step: AtomicWriteStep::Rename,
            error: Box::new(InjectedFsFaultError {
                message: "a text of the rule".to_string(),
                code: "EPERM".to_string(),
                path: "a path".to_string(),
                operation: FsFaultOperation::Rename,
                zcode_fs_fault_id: "a rule".to_string(),
            }),
        };
        let shown = "Fault { step: Some(Rename), code: Some(\"EPERM\"), .. }";
        assert_eq!(format!("{fault:?}"), shown);
    }

    /// The numbers of Linux for the codes that the cases plant.
    mod libc_code {
        pub const ENOENT: i32 = 2;
        pub const EBUSY: i32 = 16;
        pub const EPERM: i32 = 1;
        pub const EACCES: i32 = 13;
        pub const EXDEV: i32 = 18;
        pub const ENOSPC: i32 = 28;
        pub const ELOOP: i32 = 40;
    }
}
