//! Port of `apps/zcode-cli/packages/adapters/src/device/process-probe.ts`: the general process
//! probe (RSS and accumulated CPU time of a set of pids or a process group), shared by the MCP
//! 5-minute sampling and the slow Bash command sampling.
//!
//! Performance red lines bind this module:
//! - the only external processes are `ps` on macOS and `tasklist` on Windows, at most one call
//!   per sample;
//! - Linux always reads `/proc` and starts no process;
//! - each sample has a 1 second bound; a timeout or failure is "no sample this time", without
//!   retry or queueing;
//! - after 3 consecutive failures the instance is disabled until the caller `reset()`s it in the
//!   next reporting window.
//!
//! The failure budget belongs to the probe instance: each sampling scenario of a CLI process
//! (MCP, Bash commands) holds its own long-lived instance and resets it when its window changes.
//!
//! Differences from the TypeScript: sampling blocks. The 1 second race is a deadline: `ps` /
//! `tasklist` are killed by their own timeout, `/proc` scans stop at batch boundaries, and a
//! sample that finishes after the deadline is discarded as a timeout. `Date.now()` is the
//! probe's clock.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use zc_rt::{Clock, SystemClock};

use super::process_probe_darwin::{read_darwin_process_group, read_darwin_process_table};
use super::process_probe_linux::{
    LinuxProcReaders, sample_linux_process_group, sample_linux_process_trees,
};
pub use super::process_probe_shared::{
    PROCESS_PROBE_SAMPLE_TIMEOUT_MS, ProcessProbeCommandResult, ProcessProbeExecFile,
    ProcessProbeSample, ProcessTrees,
};
use super::process_probe_shared::{
    ProcessProbeFailure, default_probe_exec_file, group_process_trees, is_samplable_pid, to_sample,
};
use super::process_probe_windows::read_windows_process_memory;
use crate::network::subprocess_env::node_platform;

/// What `sample_process_trees` actually covers: Windows' tasklist has no parent pids, only the
/// direct processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProcessTreeScope {
    /// `"direct_process"`.
    DirectProcess,
    /// `"process_tree"`.
    ProcessTree,
}

/// Lists the entries of `/proc` (Linux only).
pub type ListProcDirectory = Box<dyn Fn() -> std::io::Result<Vec<String>> + Send + Sync>;
/// Reads `/proc/<pid>/stat` and `/proc/<pid>/status` (Linux only).
pub type ReadProcFile = Box<dyn Fn(&str) -> std::io::Result<String> + Send + Sync>;
/// Receives the reason of every failed sample (timeouts included).
pub type SampleFailedHook = Box<dyn Fn(&str) + Send + Sync>;

/// The options of [`create_process_probe`].
#[derive(Default)]
pub struct CreateProcessProbeOptions {
    pub exec_file: Option<ProcessProbeExecFile>,
    pub list_proc_directory: Option<ListProcDirectory>,
    /// The reason of each failed sample; the caller wires it to its debug log, the probe itself
    /// does no I/O.
    pub on_sample_failed: Option<SampleFailedHook>,
    pub platform: Option<String>,
    pub read_proc_file: Option<ReadProcFile>,
    /// The clock of the sample deadline (Rust only; the system clock when absent).
    pub clock: Option<Arc<dyn Clock>>,
}

/// The consecutive failures after which a probe stops sampling.
pub const PROCESS_PROBE_MAX_CONSECUTIVE_FAILURES: u32 = 3;

/// A process probe.
pub struct ProcessProbe {
    platform: String,
    exec_file: ProcessProbeExecFile,
    list_proc_directory: ListProcDirectory,
    read_proc_file: ReadProcFile,
    on_sample_failed: Option<SampleFailedHook>,
    clock: Arc<dyn Clock>,
    consecutive_failures: AtomicU32,
    /// The scope of this platform's `sample_process_trees`.
    pub tree_scope: ProcessTreeScope,
}

impl std::fmt::Debug for ProcessProbe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessProbe")
            .field("platform", &self.platform)
            .field("tree_scope", &self.tree_scope)
            .finish_non_exhaustive()
    }
}

/// A probe for this platform (or the given one).
pub fn create_process_probe(options: CreateProcessProbeOptions) -> ProcessProbe {
    let platform = options
        .platform
        .unwrap_or_else(|| node_platform().to_string());
    ProcessProbe {
        tree_scope: if platform == "win32" {
            ProcessTreeScope::DirectProcess
        } else {
            ProcessTreeScope::ProcessTree
        },
        platform,
        exec_file: options.exec_file.unwrap_or_else(default_probe_exec_file),
        list_proc_directory: options.list_proc_directory.unwrap_or_else(|| {
            Box::new(|| {
                std::fs::read_dir("/proc")?
                    .map(|entry| {
                        entry.map(|entry| entry.file_name().to_string_lossy().into_owned())
                    })
                    .collect()
            })
        }),
        read_proc_file: options
            .read_proc_file
            .unwrap_or_else(|| Box::new(|path| std::fs::read_to_string(path))),
        on_sample_failed: options.on_sample_failed,
        clock: options
            .clock
            .unwrap_or_else(|| Arc::new(SystemClock::new())),
        consecutive_failures: AtomicU32::new(0),
    }
}

impl ProcessProbe {
    fn report_failure<T>(&self, reason: &str) -> Option<T> {
        self.consecutive_failures.fetch_add(1, Ordering::SeqCst);
        if let Some(on_sample_failed) = &self.on_sample_failed {
            // A failing observer must not affect sampling or the business around it.
            let _ =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_sample_failed(reason)));
        }
        None
    }

    /// The single exit of a sample: timeouts, errors and failed commands are all "no sample"
    /// and count against the failure budget.
    fn sample_within_budget<T>(
        &self,
        collect: impl FnOnce(&LinuxProcReaders<'_>) -> Result<T, ProcessProbeFailure>,
    ) -> Option<T> {
        if self.consecutive_failures.load(Ordering::SeqCst)
            >= PROCESS_PROBE_MAX_CONSECUTIVE_FAILURES
        {
            return None;
        }
        let deadline = self.clock.now_ms() + PROCESS_PROBE_SAMPLE_TIMEOUT_MS;
        let clock = self.clock.clone();
        let is_expired = move || clock.now_ms() >= deadline;
        let readers = LinuxProcReaders {
            list_proc_directory: self.list_proc_directory.as_ref(),
            read_proc_file: self.read_proc_file.as_ref(),
            is_expired: Some(&is_expired),
        };
        let outcome = collect(&readers);
        if self.clock.now_ms() > deadline {
            return self.report_failure(&format!(
                "\u{91c7}\u{6837}\u{8d85}\u{8fc7} {PROCESS_PROBE_SAMPLE_TIMEOUT_MS} \u{6beb}\u{79d2}"
            ));
        }
        match outcome {
            Err(error) => self.report_failure(&error.message),
            Ok(value) => {
                self.consecutive_failures.store(0, Ordering::SeqCst);
                Some(value)
            }
        }
    }

    /// Samples the whole tree of each root pid (the root included): root pid -> samples. Roots
    /// that no longer exist are absent; `None` means no sample this time.
    pub fn sample_process_trees(&self, root_pids: &[i64]) -> Option<ProcessTrees> {
        let mut seen = HashSet::new();
        let roots: Vec<i64> = root_pids
            .iter()
            .copied()
            .filter(|pid| is_samplable_pid(*pid as f64) && seen.insert(*pid))
            .collect();
        if roots.is_empty() {
            return Some(Vec::new());
        }
        if self.platform == "win32" {
            let samples = self
                .sample_within_budget(|_| read_windows_process_memory(&self.exec_file, &roots))?;
            // tasklist has no parent pids: a Windows "tree" is the root itself (see tree_scope).
            return Some(
                samples
                    .into_iter()
                    .map(|sample| (sample.pid, vec![sample]))
                    .collect(),
            );
        }
        self.sample_within_budget(|readers| {
            if self.platform == "linux" {
                sample_linux_process_trees(readers, &roots)
            } else {
                Ok(group_process_trees(
                    &read_darwin_process_table(&self.exec_file)?,
                    &roots,
                ))
            }
        })
    }

    /// Samples a process group; on Windows (no process groups) there is never a sample and no
    /// process starts.
    pub fn sample_process_group(&self, process_group_id: i64) -> Option<Vec<ProcessProbeSample>> {
        if !is_samplable_pid(process_group_id as f64) {
            return None;
        }
        // Windows has no process group semantics and no free process tree source.
        if self.platform == "win32" {
            return None;
        }
        self.sample_within_budget(|readers| {
            if self.platform == "linux" {
                sample_linux_process_group(readers, process_group_id)
            } else {
                Ok(
                    read_darwin_process_group(&self.exec_file, process_group_id)?
                        .iter()
                        .map(to_sample)
                        .collect(),
                )
            }
        })
    }

    /// Clears the consecutive failures when the reporting window changes, so a disabled probe
    /// works again in the new window.
    pub fn reset(&self) {
        self.consecutive_failures.store(0, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn failures_disable_the_probe_until_reset() {
        let reasons = Arc::new(Mutex::new(Vec::new()));
        let seen = reasons.clone();
        let probe = create_process_probe(CreateProcessProbeOptions {
            platform: Some("linux".into()),
            list_proc_directory: Some(Box::new(|| {
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            })),
            read_proc_file: Some(Box::new(|_| {
                Err(std::io::Error::from(std::io::ErrorKind::NotFound))
            })),
            on_sample_failed: Some(Box::new(move |reason| {
                seen.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(reason.to_string())
            })),
            ..Default::default()
        });
        assert_eq!(probe.tree_scope, ProcessTreeScope::ProcessTree);
        for _ in 0..4 {
            assert!(probe.sample_process_trees(&[1]).is_none());
        }
        assert_eq!(
            reasons.lock().unwrap_or_else(|p| p.into_inner()).len(),
            3,
            "disabled after three failures"
        );
        assert!(
            reasons.lock().unwrap_or_else(|p| p.into_inner())[0]
                .starts_with("/proc \u{4e0d}\u{53ef}\u{8bfb}: ")
        );
        probe.reset();
        assert!(probe.sample_process_trees(&[1]).is_none());
        assert_eq!(reasons.lock().unwrap_or_else(|p| p.into_inner()).len(), 4);
        assert_eq!(probe.sample_process_trees(&[0, -1]), Some(Vec::new()));
    }

    #[test]
    fn this_process_is_sampled_from_proc() {
        let probe = create_process_probe(CreateProcessProbeOptions {
            platform: Some("linux".into()),
            ..Default::default()
        });
        let pid = i64::from(std::process::id());
        let trees = probe.sample_process_trees(&[pid]).expect("a sample");
        let samples = &trees
            .iter()
            .find(|(root, _)| *root == pid)
            .expect("own tree")
            .1;
        assert!(
            samples[0].rss_kb > 0 && samples[0].cpu_time_ms.is_some(),
            "{samples:?}"
        );
        let windows = create_process_probe(CreateProcessProbeOptions {
            platform: Some("win32".into()),
            ..Default::default()
        });
        assert_eq!(windows.tree_scope, ProcessTreeScope::DirectProcess);
        assert_eq!(windows.sample_process_group(5), None);
    }
}
