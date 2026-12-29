//! Port of `packages/services/src/process/processTreeTypes.ts` (72 lines).
//!
//! The types of the process tree functions: finding what a child process has started, and ending
//! all of it.
//!
//! Types only, proven by the files that use them; none of them leaves the process.
//!
//! [`ProcessIdentity`] has a debug text by hand that shows its start time as "present": on darwin
//! that text holds the process's command line, and a user can have typed a key into one.
//!
//! Differences:
//! - A log call takes texts, as [`ServiceLogger`] does; the original passes any values. An absent
//!   `debug` is the trait's own empty one. [`ServiceLogger`] fits the original's interface by its
//!   shape; here it implements the trait.
//! - The error of a `taskkill` run, `unknown` in the original, is [`WindowsTaskkillError`]: the
//!   users of the type read a `code` from it and log it. A runner blocks until the command ends.

use std::sync::Arc;

use zc_shared::zcode_task_types_core::TraceId;

use crate::logger::service_logger::ServiceLogger;

/// Where the process tree functions report to.
pub trait ProcessTreeTerminatorLogger: Send + Sync {
    /// Reports a detail.
    fn debug(&self, _trace_id: Option<&str>, _args: &[&str]) {}
    /// Reports a problem.
    fn warn(&self, trace_id: Option<&str>, args: &[&str]);
}

impl ProcessTreeTerminatorLogger for ServiceLogger {
    fn debug(&self, trace_id: Option<&str>, args: &[&str]) {
        ServiceLogger::debug(self, trace_id, args);
    }

    fn warn(&self, trace_id: Option<&str>, args: &[&str]) {
        ServiceLogger::warn(self, trace_id, args);
    }
}

/// One run of `taskkill`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowsTaskkillRequest {
    /// Whether the process is ended by force.
    pub force: bool,
    /// The process.
    pub pid: u32,
    /// How long the command may take, in milliseconds.
    pub timeout_ms: u64,
}

/// Why a run of `taskkill` failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsTaskkillError {
    /// The exit code, or the system's name of the error.
    pub code: Option<String>,
    /// The error's text.
    pub message: String,
}

/// How a run of `taskkill` ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowsTaskkillResult {
    /// The failure, if it failed.
    pub error: Option<WindowsTaskkillError>,
    /// What the command wrote to its standard error.
    pub stderr: Option<String>,
}

/// Runs `taskkill`.
pub type WindowsTaskkillRunner =
    Arc<dyn Fn(&WindowsTaskkillRequest) -> WindowsTaskkillResult + Send + Sync>;

/// Reads the time a child process was seen to exit, in milliseconds since the epoch.
pub type OwnedProcessExitedAtResolver = Arc<dyn Fn() -> Option<i64> + Send + Sync>;

/// How a process tree is ended.
#[derive(Clone, Default)]
pub struct ProcessTreeTerminatorOptions {
    /// The trace the reports belong to.
    pub trace_id: Option<TraceId>,
    /// Where to report to.
    pub log: Option<Arc<dyn ProcessTreeTerminatorLogger>>,
    /// After how many milliseconds what is left is ended by force.
    pub force_after_ms: Option<u64>,
    /// Whether the program stays alive for the timer of that step.
    pub keep_force_timer_ref: Option<bool>,
    /// The process group of its own that a POSIX host gave the child when it started it; used only
    /// to bound the cleanup.
    pub owned_process_group_id: Option<u32>,
    /// When a Windows host started the child, in milliseconds since the epoch; with the time of the
    /// exit it bounds which descendants belong to a root that is gone.
    pub owned_process_started_at_ms: Option<i64>,
    /// When the Windows root was seen to exit; a descendant that a reused process id started later
    /// is never claimed.
    pub owned_process_exited_at_ms: Option<i64>,
    /// Reads the true time of the child's exit when an asynchronous query has finished.
    pub resolve_owned_process_exited_at_ms: Option<OwnedProcessExitedAtResolver>,
    /// Runs `taskkill`; the default starts the real command, a test can replace it.
    pub windows_taskkill_runner: Option<WindowsTaskkillRunner>,
    /// How long one `taskkill` may take, in milliseconds; two seconds by default.
    pub windows_taskkill_timeout_ms: Option<u64>,
    /// When the whole Windows cleanup must be over, in milliseconds since the epoch: snapshots, end
    /// of input, `taskkill` and watching for the exit.
    pub windows_cleanup_deadline_at_ms: Option<i64>,
}

/// Tells one process from a later one with the same id.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ProcessIdentity {
    /// The parent's process id.
    pub parent_pid: u32,
    /// The process id.
    pub pid: u32,
    /// The process group.
    pub process_group_id: Option<u32>,
    /// When the process started, as the system's process table writes it. On darwin the whole
    /// command line follows it.
    pub start_time: String,
}

impl std::fmt::Debug for ProcessIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ProcessIdentity {
            parent_pid,
            pid,
            process_group_id,
            start_time: _,
        } = self;
        f.debug_struct("ProcessIdentity")
            .field("parent_pid", parent_pid)
            .field("pid", pid)
            .field("process_group_id", process_group_id)
            .field("start_time", &"present")
            .finish()
    }
}

/// Which processes still belong to a child.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessTreeOwnershipResolution {
    /// Whether the child itself is still the one that was started.
    pub child_still_owned: bool,
    /// The processes that belong to it now.
    pub current_identities: Vec<ProcessIdentity>,
    /// Every process known to have belonged to it.
    pub known_identities: Vec<ProcessIdentity>,
}

/// What was left when a process tree was ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessTreeTerminationResult {
    /// The processes that are still there.
    pub remaining_pids: Vec<u32>,
}

/// Whether the process table could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessIdentityVerification {
    /// `"verified"`
    Verified,
    /// `"unavailable"`
    Unavailable,
}

/// A process tree at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessTreeSnapshot {
    /// The root.
    pub root_pid: u32,
    /// Everything below it.
    pub descendant_pids: Vec<u32>,
    /// The identities of the processes.
    pub identities: Vec<ProcessIdentity>,
    /// When the Windows process table could not be read, empty `identities` do not mean that the
    /// tree has ended.
    pub identity_verification: Option<ProcessIdentityVerification>,
}

/// How a process tree is ended and waited for.
#[derive(Clone, Default)]
pub struct ProcessTreeTerminatorWaitOptions {
    /// How it is ended.
    pub terminator: ProcessTreeTerminatorOptions,
    /// The tree, when it was read before.
    pub snapshot: Option<ProcessTreeSnapshot>,
    /// How long to wait after the step by force, in milliseconds.
    pub wait_after_force_ms: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_debug_text_shows_the_start_time_of_an_identity() {
        const MARK: &str = "marked-start-time";
        let identity = |start_time: &str| ProcessIdentity {
            parent_pid: 4_001,
            pid: 4_002,
            process_group_id: Some(4_003),
            start_time: start_time.to_string(),
        };
        let texts = [
            ("identity", format!("{:?}", identity(MARK))),
            (
                "ownership",
                format!(
                    "{:?}",
                    ProcessTreeOwnershipResolution {
                        child_still_owned: true,
                        current_identities: vec![identity(MARK)],
                        known_identities: vec![identity(MARK)],
                    }
                ),
            ),
            (
                "snapshot",
                format!(
                    "{:?}",
                    ProcessTreeSnapshot {
                        root_pid: 4_002,
                        descendant_pids: Vec::new(),
                        identities: vec![identity(MARK)],
                        identity_verification: None,
                    }
                ),
            ),
        ];
        let shown: Vec<&str> = texts
            .iter()
            .filter(|(_, text)| text.contains(MARK))
            .map(|(name, _)| *name)
            .collect();
        assert!(shown.is_empty(), "the start time is shown by: {shown:?}");
        let silent: Vec<&str> = texts
            .iter()
            .filter(|(_, text)| {
                !["4001", "4002", "4003", "present"]
                    .iter()
                    .all(|part| text.contains(part))
            })
            .map(|(name, _)| *name)
            .collect();
        assert!(silent.is_empty(), "a member is missing in: {silent:?}");
        assert!(identity(MARK) == identity(MARK), "equal identities differ");
        assert!(
            identity(MARK) != identity("another"),
            "identities of two start times are equal"
        );
    }
}
