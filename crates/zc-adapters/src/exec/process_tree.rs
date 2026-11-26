//! Port of `apps/zcode-cli/packages/adapters/src/exec/process-tree.ts`: stopping the processes
//! of an execution.
//!
//! Differences from the TypeScript:
//! - The process table walk and the signals are `zc_rt::child::signal_process_tree` (it reads
//!   `/proc` on Linux and `ps -A -o pid= -o ppid=` elsewhere, as the original's
//!   `collectPosixDescendantPids` does with `ps`).
//! - A generic (non-Bash) child is a `zc_rt::child::RunningChild` started with
//!   [`generic_kill_policy`]; [`terminate_generic_posix_process_group`] asks its supervisor for
//!   `SIGTERM` now and `SIGKILL` after 750 ms while anything of it is alive. The supervisor signals
//!   the descendants it finds in the process table too, not only the process group.
//! - [`signal_name`] is added: the names Node reports for a terminating signal.

use std::time::Duration;

use libc::c_int;
use zc_rt::child::{KillPolicy, RunningChild};

const GENERIC_SIGTERM_TO_SIGKILL_MS: u64 = 750;
/// The delay between `SIGTERM` and `SIGKILL` for a Bash command's tree.
pub const BASH_SIGTERM_TO_SIGKILL_MS: u64 = 1_500;

/// Sends `signal` to the process group `root_pid` leads (or to the process alone) and to every
/// descendant found right before. Roots of pid 1 or less are ignored.
pub fn signal_posix_process_tree(root_pid: i32, signal: c_int) {
    if root_pid <= 1 {
        return;
    }
    zc_rt::child::signal_process_tree(root_pid, signal, true);
}

/// The termination timings of a generic child: `SIGKILL` 750 ms after `SIGTERM`.
pub fn generic_kill_policy() -> KillPolicy {
    KillPolicy {
        term_to_kill: Duration::from_millis(GENERIC_SIGTERM_TO_SIGKILL_MS),
        ..KillPolicy::default()
    }
}

/// Stops a generic child: `SIGTERM` to its group now, `SIGKILL` after 750 ms if it is still
/// alive (the child must have been started with [`generic_kill_policy`]).
pub fn terminate_generic_posix_process_group(child: &RunningChild) {
    child.kill_tree();
}

/// The name Node gives a signal number (`SIGTERM`); `SIG<number>` for one it does not name.
pub fn signal_name(signal: c_int) -> String {
    let names: [(c_int, &str); 23] = [
        (libc::SIGHUP, "SIGHUP"),
        (libc::SIGINT, "SIGINT"),
        (libc::SIGQUIT, "SIGQUIT"),
        (libc::SIGILL, "SIGILL"),
        (libc::SIGTRAP, "SIGTRAP"),
        (libc::SIGABRT, "SIGABRT"),
        (libc::SIGBUS, "SIGBUS"),
        (libc::SIGFPE, "SIGFPE"),
        (libc::SIGKILL, "SIGKILL"),
        (libc::SIGUSR1, "SIGUSR1"),
        (libc::SIGSEGV, "SIGSEGV"),
        (libc::SIGUSR2, "SIGUSR2"),
        (libc::SIGPIPE, "SIGPIPE"),
        (libc::SIGALRM, "SIGALRM"),
        (libc::SIGTERM, "SIGTERM"),
        (libc::SIGCHLD, "SIGCHLD"),
        (libc::SIGCONT, "SIGCONT"),
        (libc::SIGSTOP, "SIGSTOP"),
        (libc::SIGTSTP, "SIGTSTP"),
        (libc::SIGTTIN, "SIGTTIN"),
        (libc::SIGTTOU, "SIGTTOU"),
        (libc::SIGXCPU, "SIGXCPU"),
        (libc::SIGXFSZ, "SIGXFSZ"),
    ];
    names
        .iter()
        .find(|(number, _)| *number == signal)
        .map_or_else(|| format!("SIG{signal}"), |(_, name)| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_names_and_the_generic_policy() {
        assert_eq!(signal_name(libc::SIGTERM), "SIGTERM");
        assert_eq!(signal_name(libc::SIGKILL), "SIGKILL");
        assert_eq!(signal_name(77), "SIG77");
        assert_eq!(
            generic_kill_policy().term_to_kill,
            Duration::from_millis(750)
        );
        signal_posix_process_tree(1, libc::SIGTERM);
        signal_posix_process_tree(0, libc::SIGTERM);
    }
}
