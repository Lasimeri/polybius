//! Port of `packages/shared/src/node/lockInstanceObserver.ts`: remembers when a lock instance
//! was first seen, for locks whose own timestamps are unusable.
//!
//! Differences from the TypeScript:
//! - `fs.Stats` is [`std::fs::Metadata`]; the four numbers of the identity are read from it
//!   (`dev`, `ino`, the birth time and the modification time in milliseconds, the way Node
//!   derives `birthtimeMs` and `mtimeMs`). A file system that reports no birth time gives `0`,
//!   which is what Node reports when `statx` carries no birth time.
//! - The observer is a boxed `FnMut` (it owns a map), so it is not `Fn`; `Send` lets a lock wait
//!   run on a worker thread.
//! - Lock paths are [`Path`]s.

use std::collections::HashMap;
use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use zc_json::number::to_js_string;

/// Reports when the lock instance at a path was first observed: `(lock path, stat of the lock,
/// now in epoch milliseconds) -> first observation time in epoch milliseconds`.
pub type ObserveLockInstance = Box<dyn FnMut(&Path, &Metadata, f64) -> f64 + Send>;

/// `stat.mtimeMs`: the modification time in epoch milliseconds, fractional like Node's.
pub(crate) fn mtime_ms(stat: &Metadata) -> f64 {
    stat.mtime() as f64 * 1000.0 + stat.mtime_nsec() as f64 / 1_000_000.0
}

/// `stat.birthtimeMs`: the creation time in epoch milliseconds, `0` when the file system does not
/// report one.
pub(crate) fn birthtime_ms(stat: &Metadata) -> f64 {
    match stat
        .created()
        .map(|created| created.duration_since(UNIX_EPOCH))
    {
        Ok(Ok(elapsed)) => elapsed.as_secs_f64() * 1000.0,
        _ => 0.0,
    }
}

/// What was seen of one lock path: when it was first seen and which instance it was.
struct Observation {
    first_observed_at: f64,
    identity: String,
}

/// Creates an observer with its own memory of lock paths.
pub fn create_lock_instance_observer() -> ObserveLockInstance {
    let mut observations: HashMap<PathBuf, Observation> = HashMap::new();

    Box::new(move |lock_path, lock_stat, observed_at| {
        let identity = format!(
            "{}:{}:{}:{}",
            lock_stat.dev(),
            lock_stat.ino(),
            to_js_string(birthtime_ms(lock_stat)),
            to_js_string(mtime_ms(lock_stat)),
        );
        if let Some(previous) = observations.get(lock_path)
            && previous.identity == identity
        {
            return previous.first_observed_at;
        }

        // An invalid timestamp twice over can only count its grace from the moment this lock
        // instance was first seen. A lock replaced by a later writer must reset: it cannot
        // inherit the time a waiter spent on the old lock.
        observations.insert(
            lock_path.to_path_buf(),
            Observation {
                first_observed_at: observed_at,
                identity,
            },
        );
        observed_at
    })
}

#[cfg(test)]
pub(crate) mod scratch {
    //! Scratch directories beside the test executable (never the system temporary directory).

    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    /// A fresh directory that is deleted again when the value is dropped.
    pub(crate) struct Scratch {
        dir: PathBuf,
    }

    impl Scratch {
        /// Creates `<test executable directory>/s10-scratch/<name>-<pid>-<n>`.
        pub(crate) fn new(name: &str) -> Scratch {
            let base = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            let dir = base.join("s10-scratch").join(format!(
                "{name}-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            std::fs::create_dir_all(&dir).expect("the scratch directory can be created");
            Scratch { dir }
        }

        /// The directory.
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
    use std::fs::{self, File, OpenOptions};
    use std::time::{Duration, SystemTime};

    use super::scratch::Scratch;
    use super::*;

    fn touch(path: &Path, text: &str) -> Metadata {
        fs::write(path, text).expect("the file can be written");
        fs::metadata(path).expect("the file can be read")
    }

    fn set_mtime(path: &Path, seconds_after_epoch: u64) -> Metadata {
        let file: File = OpenOptions::new()
            .write(true)
            .open(path)
            .expect("the file can be opened");
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds_after_epoch))
            .expect("the modification time can be set");
        fs::metadata(path).expect("the file can be read")
    }

    #[test]
    fn a_repeated_sighting_of_one_instance_keeps_the_first_time() {
        let scratch = Scratch::new("observer-same");
        let lock = scratch.path().join("a.lock");
        let stat = touch(&lock, "x");
        let mut observe = create_lock_instance_observer();
        assert_eq!(observe(&lock, &stat, 1_000.0), 1_000.0);
        assert_eq!(observe(&lock, &stat, 1_500.0), 1_000.0);
        assert_eq!(observe(&lock, &stat, 9_999.0), 1_000.0);
    }

    #[test]
    fn a_replaced_instance_restarts_the_clock() {
        let scratch = Scratch::new("observer-replaced");
        let lock = scratch.path().join("a.lock");
        touch(&lock, "x");
        let first = set_mtime(&lock, 1_700_000_000);
        let mut observe = create_lock_instance_observer();
        assert_eq!(observe(&lock, &first, 1_000.0), 1_000.0);
        let second = set_mtime(&lock, 1_700_000_100);
        assert_eq!(observe(&lock, &second, 2_000.0), 2_000.0);
        assert_eq!(observe(&lock, &second, 3_000.0), 2_000.0);
        // Going back to the first identity is a new instance as well: only the last is kept.
        let again = set_mtime(&lock, 1_700_000_000);
        assert_eq!(observe(&lock, &again, 4_000.0), 4_000.0);
    }

    #[test]
    fn lock_paths_are_tracked_separately() {
        let scratch = Scratch::new("observer-paths");
        let one = scratch.path().join("one.lock");
        let two = scratch.path().join("two.lock");
        let one_stat = touch(&one, "1");
        let two_stat = touch(&two, "2");
        let mut observe = create_lock_instance_observer();
        assert_eq!(observe(&one, &one_stat, 10.0), 10.0);
        assert_eq!(observe(&two, &two_stat, 20.0), 20.0);
        assert_eq!(observe(&one, &one_stat, 30.0), 10.0);
        assert_eq!(observe(&two, &two_stat, 40.0), 20.0);
    }

    #[test]
    fn two_observers_do_not_share_memory() {
        let scratch = Scratch::new("observer-memory");
        let lock = scratch.path().join("a.lock");
        let stat = touch(&lock, "x");
        let mut first = create_lock_instance_observer();
        let mut second = create_lock_instance_observer();
        assert_eq!(first(&lock, &stat, 100.0), 100.0);
        assert_eq!(second(&lock, &stat, 200.0), 200.0);
        assert_eq!(first(&lock, &stat, 300.0), 100.0);
    }

    #[test]
    fn stat_times_follow_the_node_definitions() {
        let scratch = Scratch::new("observer-times");
        let lock = scratch.path().join("a.lock");
        touch(&lock, "x");
        let stat = set_mtime(&lock, 1_700_000_000);
        assert_eq!(mtime_ms(&stat), 1_700_000_000_000.0);
        assert!(birthtime_ms(&stat) >= 0.0);
    }
}
