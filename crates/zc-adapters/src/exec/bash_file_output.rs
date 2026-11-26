//! Port of `apps/zcode-cli/packages/adapters/src/exec/bash-file-output.ts`: the one output file
//! of a Bash command (its stdout and stderr together), its size watcher, its progress reads and
//! the result read from it.
//!
//! Differences from the TypeScript:
//! - The original hands the file descriptor to the child as its stdout and stderr. `zc_rt::child`
//!   gives a child pipes only, so the adapter makes the shell redirect itself into this file
//!   (`exec >>'<path>' 2>&1`, see `node_execution_adapter_run`) and appends what still reaches
//!   the pipes through [`BashFileOutput::append`]. The handle opened by `prepare` (append,
//!   create, no symlink follow, mode 0600) stays open for that until `close`.
//! - Timers are threads of `zc_rt::registry` that wait on a cancel token; once
//!   [`BashFileOutput::stop_watching`] has returned, no size check and no progress read of the
//!   file reports any more.
//! - NOT PORTED: `diagnoseLostBashOutput` (it needs `statfs`, a libc call that the unsafe-code
//!   rule keeps out of this crate); it reports nothing.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zc_contracts::interfaces::execution_port::{ExecutionOutputPreview, ExecutionStreamResult};
use zc_rt::{CancelReason, CancelToken};

use super::bash_output_preview::build_bash_output_preview;
use super::bash_progress_poller::{Unsubscribe, subscribe_bash_output_progress};
use super::execution_utils::node_error_code;
use super::output_encoding::decode_execution_output_buffer;

const OUTPUT_WATCH_INTERVAL_MS: u64 = 5_000;
const OUTPUT_FILE_MODE: u32 = 0o600;
const PROGRESS_TAIL_MAX_BYTES: u64 = 4096;

/// What a progress read reports: the tail read and its preview.
pub type ProgressCallback =
    Arc<dyn Fn(&ExecutionStreamResult, &ExecutionOutputPreview) + Send + Sync>;

#[derive(Default)]
struct Watchers {
    limit: Option<CancelToken>,
    progress_delay: Option<CancelToken>,
    progress: Option<Unsubscribe>,
}

/// The output file of a Bash command.
pub struct BashFileOutput {
    /// Where the file is.
    pub path: String,
    platform: String,
    legacy_encoding: Option<String>,
    handle: Mutex<Option<File>>,
    created: bool,
    prepared: bool,
    watchers: Arc<Mutex<Watchers>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl BashFileOutput {
    /// A file at `path`, not yet opened.
    pub fn new(path: String, platform: &str, legacy_encoding: Option<String>) -> BashFileOutput {
        BashFileOutput {
            path,
            platform: platform.to_string(),
            legacy_encoding,
            handle: Mutex::new(None),
            created: false,
            prepared: false,
            watchers: Arc::new(Mutex::new(Watchers::default())),
        }
    }

    /// Creates the directory and opens the file for appending (it is created with mode 0600
    /// and a symlink in its place is refused).
    pub fn prepare(&mut self) -> io::Result<()> {
        if let Some(parent) = Path::new(&self.path).parent() {
            std::fs::create_dir_all(parent)?;
        }
        let existed = match std::fs::symlink_metadata(&self.path) {
            Ok(_) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error),
        };
        // Windows (out of scope here) would need "w": MSYS reads an append-only handle as read
        // only.
        let mut options = OpenOptions::new();
        if self.platform == "win32" {
            options.write(true).create(true).truncate(true);
        } else {
            options
                .append(true)
                .create(true)
                .custom_flags(libc::O_NOFOLLOW)
                .mode(OUTPUT_FILE_MODE);
        }
        let file = options.open(&self.path)?;
        *lock(&self.handle) = Some(file);
        self.created = !existed;
        self.prepared = true;
        Ok(())
    }

    /// Appends bytes that reached the child's pipes instead of the file.
    pub fn append(&self, bytes: &[u8]) {
        if let Some(file) = lock(&self.handle).as_mut() {
            // Output that cannot be written is lost as the child's own failed write would be.
            let _ = file.write_all(bytes);
        }
    }

    /// Closes the handle (a failure to close never changes the result).
    pub fn close(&self) {
        lock(&self.handle).take();
    }

    /// Closes the handle and removes the file if this output created it.
    pub fn discard(&mut self) {
        self.close();
        if self.created {
            // A failed removal must not replace the real result, and a file that existed
            // before is never removed.
            let _ = std::fs::remove_file(&self.path);
        }
        self.prepared = false;
    }

    /// Checks the size every 5 s and calls `on_limit` once when it exceeds `max_bytes`.
    pub fn watch_limit(&self, max_bytes: i64, on_limit: Arc<dyn Fn() + Send + Sync>) {
        self.stop_watching();
        let token = CancelToken::new();
        lock(&self.watchers).limit = Some(token.clone());
        let path = self.path.clone();
        let watchers = self.watchers.clone();
        let _handle = zc_rt::registry::spawn("zc-bash-output-limit", move || {
            loop {
                if token.wait(Duration::from_millis(OUTPUT_WATCH_INTERVAL_MS)) {
                    return;
                }
                let Ok(metadata) = std::fs::metadata(&path) else {
                    continue;
                };
                // A check that returns after the exit or a hand-over must not stop the new
                // state: only the current watcher may act.
                let mut current = lock(&watchers);
                let still_current = current
                    .limit
                    .as_ref()
                    .is_some_and(|active| !active.is_cancelled());
                if token.is_cancelled() || !still_current || metadata.len() as i64 <= max_bytes {
                    continue;
                }
                current.limit = None;
                drop(current);
                on_limit();
                return;
            }
        });
    }

    /// Stops the size watcher and the progress reads. When it returns, neither reports again.
    pub fn stop_watching(&self) {
        let unsubscribe = {
            let mut watchers = lock(&self.watchers);
            for token in [watchers.limit.take(), watchers.progress_delay.take()]
                .into_iter()
                .flatten()
            {
                token.cancel(CancelReason::Shutdown);
            }
            watchers.progress.take()
        };
        if let Some(unsubscribe) = unsubscribe {
            unsubscribe.unsubscribe();
        }
    }

    /// After `delay_ms`, reads the tail of the file (at most `max_bytes`, capped at 4 KiB) every
    /// `interval_ms` on the shared poller and reports it with its preview.
    pub fn watch_progress(
        &self,
        max_bytes: u64,
        delay_ms: u64,
        interval_ms: u64,
        on_read: ProgressCallback,
    ) {
        let previous = {
            let mut watchers = lock(&self.watchers);
            if let Some(token) = watchers.progress_delay.take() {
                token.cancel(CancelReason::Superseded);
            }
            watchers.progress.take()
        };
        if let Some(unsubscribe) = previous {
            unsubscribe.unsubscribe();
        }
        let delay = CancelToken::new();
        lock(&self.watchers).progress_delay = Some(delay.clone());
        let watchers = self.watchers.clone();
        let path = self.path.clone();
        let legacy = self.legacy_encoding.clone();
        let _handle = zc_rt::registry::spawn("zc-bash-progress-delay", move || {
            if delay.wait(Duration::from_millis(delay_ms)) {
                return;
            }
            let mut current = lock(&watchers);
            if delay.is_cancelled() {
                return;
            }
            current.progress_delay = None;
            let previous_lines = Mutex::new(0i64);
            let tail_bytes = max_bytes.min(PROGRESS_TAIL_MAX_BYTES) as i64;
            current.progress = Some(subscribe_bash_output_progress(
                interval_ms,
                Box::new(move |is_active| {
                    let Ok((output, bytes_read)) =
                        read_bash_output(&path, tail_bytes, true, legacy.as_deref())
                    else {
                        return;
                    };
                    // The shared timer serves other commands too; a read that finishes after
                    // this subscription ended is dropped.
                    if !is_active() {
                        return;
                    }
                    let mut previous_lines = lock(&previous_lines);
                    let preview = build_bash_output_preview(
                        &output.text,
                        bytes_read,
                        output.bytes,
                        *previous_lines,
                    );
                    *previous_lines = preview.total_lines;
                    on_read(&output, &preview);
                }),
            ));
        });
    }

    /// The result read from the start of the file (at most `max_bytes`); a file that cannot be
    /// read gives a notice as its text.
    pub fn result(&self, max_bytes: i64) -> ExecutionStreamResult {
        if !self.prepared {
            return empty_stream();
        }
        match read_bash_output(
            &self.path,
            max_bytes,
            false,
            self.legacy_encoding.as_deref(),
        ) {
            Ok((result, _)) => result,
            Err(error) => ExecutionStreamResult {
                text: format!(
                    "<bash output unavailable: output file {} could not be read ({}).>",
                    self.path,
                    node_error_code(&error)
                ),
                bytes: 0,
                truncated: false,
                artifact_path: None,
                artifact_bytes: None,
                artifact_truncated: None,
            },
        }
    }
}

impl Drop for BashFileOutput {
    fn drop(&mut self) {
        self.stop_watching();
    }
}

fn empty_stream() -> ExecutionStreamResult {
    ExecutionStreamResult {
        text: String::new(),
        bytes: 0,
        truncated: false,
        artifact_path: None,
        artifact_bytes: None,
        artifact_truncated: None,
    }
}

/// Reads at most `max_bytes` of the file at `path`, from its start or (with `tail`) its end;
/// returns the stream result (with the file as its artifact) and the number of bytes read.
pub fn read_bash_output(
    path: &str,
    max_bytes: i64,
    tail: bool,
    legacy_encoding: Option<&str>,
) -> io::Result<(ExecutionStreamResult, i64)> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let length = size.min(u64::try_from(max_bytes.max(0)).unwrap_or(0));
    let offset = if tail { size - length } else { 0 };
    file.seek(SeekFrom::Start(offset))?;
    let mut buffer = Vec::with_capacity(length as usize);
    file.take(length).read_to_end(&mut buffer)?;
    let bytes_read = buffer.len() as u64;
    Ok((
        ExecutionStreamResult {
            text: decode_execution_output_buffer(&buffer, legacy_encoding),
            bytes: size as i64,
            truncated: size > bytes_read,
            artifact_path: Some(path.to_string()),
            artifact_bytes: Some(size as i64),
            artifact_truncated: Some(false),
        },
        bytes_read as i64,
    ))
}

/// What could not be diagnosed: see the module text (always `None`).
pub fn diagnose_lost_bash_output(_output_path: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn scratch(name: &str) -> String {
        let dir = std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("it is in a directory")
            .join(format!("bash-file-output-{}-{name}", std::process::id()));
        dir.join("out.log").to_string_lossy().into_owned()
    }

    #[test]
    fn a_prepared_file_appends_reads_and_is_discarded() {
        let path = scratch("basic");
        let mut output = BashFileOutput::new(path.clone(), "linux", None);
        assert_eq!(output.result(10), empty_stream());
        output.prepare().unwrap();
        output.append(b"hello\nworld\n");
        let result = output.result(5);
        assert_eq!(result.text, "hello");
        assert_eq!(result.bytes, 12);
        assert!(result.truncated);
        assert_eq!(result.artifact_path.as_deref(), Some(path.as_str()));
        let (tail, read) = read_bash_output(&path, 6, true, None).unwrap();
        assert_eq!((tail.text.as_str(), read), ("world\n", 6));
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        output.discard();
        assert!(!Path::new(&path).exists());
    }

    #[test]
    fn progress_reads_report_until_watching_stops() {
        let path = scratch("progress");
        let mut output = BashFileOutput::new(path, "linux", None);
        output.prepare().unwrap();
        output.append(b"a\nb\n");
        let seen = Arc::new(AtomicUsize::new(0));
        let sink = seen.clone();
        output.watch_progress(
            4096,
            5,
            9,
            Arc::new(move |result, preview| {
                assert_eq!(result.text, "a\nb\n");
                assert_eq!(preview.total_lines, 3);
                sink.fetch_add(1, Ordering::SeqCst);
            }),
        );
        std::thread::sleep(Duration::from_millis(80));
        output.stop_watching();
        let after = seen.load(Ordering::SeqCst);
        assert!(after > 0);
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(seen.load(Ordering::SeqCst), after);
        output.discard();
    }
}
