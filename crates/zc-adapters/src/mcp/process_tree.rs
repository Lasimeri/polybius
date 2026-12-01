//! Port of `apps/zcode-cli/packages/adapters/src/mcp/process-tree.ts`: stopping the whole
//! process tree of a stdio MCP server.
//!
//! POSIX sequence as the original: SIGINT, up to 250 ms for every process of the tree to end,
//! SIGTERM, up to 750 ms, then SIGKILL to the tree as it is now, 250 ms to verify, polled every
//! 25 ms. Differences:
//! - Signals go through `zc_rt::child::signal_process_tree` (this crate has no `unsafe`): one
//!   call signals the process group the server leads and every descendant in the process
//!   table; a process of the tree that left the group is signalled on its own. The polybius
//!   stdio transport starts every server as the leader of its own process group (the SDK does
//!   not, so the original's group signal finds no group there); a group member can receive a
//!   step's signal twice, as in the original when the group exists.
//! - The process table is read from `/proc` (`ps -A -o pid= -o ppid= -o pgid=` where there is
//!   no `/proc`) instead of `pgrep -P` per process; a process is alive while it is in the table
//!   and not a zombie.
//! - The living members of the server's process group belong to its tree, also after the
//!   server itself exited (the original returns at once when the server is gone and leaves
//!   what it started running, for example after a crash).
//! - Windows (`taskkill /T /F`) is not ported: the port runs on Linux and macOS.
//! - The options of the TypeScript (injected `kill`, `execFile`, `sleep`, `now`, `platform`)
//!   are not ported; the tests use real processes.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use libc::c_int;

const POSIX_PROCESS_TREE_GRACE_MS: u64 = 250;
const POSIX_PROCESS_TREE_FORCE_MS: u64 = 750;
const POSIX_PROCESS_TREE_VERIFY_MS: u64 = 250;
const POSIX_PROCESS_TREE_POLL_MS: u64 = 25;

/// One row of the process table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessRow {
    /// The process.
    pub pid: i32,
    /// Its parent.
    pub ppid: i32,
    /// Its process group.
    pub pgid: i32,
    /// It has exited and waits for its parent (state `Z`).
    pub zombie: bool,
}

/// `terminateMcpStdioProcessTree` (POSIX): the error names the processes SIGKILL did not end.
pub fn terminate_mcp_stdio_process_tree(pid: i32) -> Result<(), String> {
    if pid <= 1 {
        return Ok(());
    }
    let table = process_table();
    let mut descendants = collect_descendant_pids(&table, pid);
    descendants.reverse();
    let tree_pids = unique_pids(
        descendants
            .into_iter()
            .chain(group_members(&table, pid))
            .chain([pid]),
    );
    if !tree_pids.iter().any(|tree_pid| is_process_alive(*tree_pid)) {
        return Ok(());
    }

    signal_tree(pid, &tree_pids, libc::SIGINT);
    if wait_until_all_exited(&tree_pids, POSIX_PROCESS_TREE_GRACE_MS) {
        return Ok(());
    }
    signal_tree(pid, &tree_pids, libc::SIGTERM);
    if wait_until_all_exited(&tree_pids, POSIX_PROCESS_TREE_FORCE_MS) {
        return Ok(());
    }
    let mut latest = collect_descendant_pids(&process_table(), pid);
    latest.reverse();
    let final_pids = unique_pids(latest.into_iter().chain(tree_pids));
    signal_tree(pid, &final_pids, libc::SIGKILL);
    wait_until_all_exited(&final_pids, POSIX_PROCESS_TREE_VERIFY_MS);
    let remaining: Vec<String> = final_pids
        .iter()
        .filter(|tree_pid| is_process_alive(**tree_pid))
        .map(i32::to_string)
        .collect();
    if remaining.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "SIGKILL failed for MCP stdio process tree pid={pid} remaining={}",
            remaining.join(",")
        ))
    }
}

/// One step's signal: the group `root` leads and its descendants, then every living process of
/// `tree` outside that group.
fn signal_tree(root: i32, tree: &[i32], signal: c_int) {
    zc_rt::child::signal_process_tree(root, signal, true);
    let table = process_table();
    for pid in tree {
        if let Some(row) = table.iter().find(|row| row.pid == *pid)
            && !row.zombie
            && row.pgid != root
            && *pid != root
        {
            zc_rt::child::signal_process_tree(*pid, signal, false);
        }
    }
}

/// `waitUntilAllExited`: true once none of `pids` is alive, false when `timeout_ms` passed.
fn wait_until_all_exited(pids: &[i32], timeout_ms: u64) -> bool {
    let started = Instant::now();
    loop {
        if !pids.iter().any(|pid| is_process_alive(*pid)) {
            return true;
        }
        if started.elapsed() >= Duration::from_millis(timeout_ms) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(POSIX_PROCESS_TREE_POLL_MS));
    }
}

/// The living members of the process group `group` (the processes a server left behind when
/// it exited first; they count as its tree).
fn group_members(table: &[ProcessRow], group: i32) -> Vec<i32> {
    table
        .iter()
        .filter(|row| row.pgid == group && row.pid != group && !row.zombie)
        .map(|row| row.pid)
        .collect()
}

/// `uniquePids`: positive pids, first occurrence kept.
fn unique_pids(pids: impl IntoIterator<Item = i32>) -> Vec<i32> {
    let mut seen = HashSet::new();
    pids.into_iter()
        .filter(|pid| *pid > 0 && seen.insert(*pid))
        .collect()
}

/// `collectDescendantPids`: children first, each followed by its own descendants.
fn collect_descendant_pids(table: &[ProcessRow], pid: i32) -> Vec<i32> {
    let mut seen = HashSet::from([pid]);
    let mut out = Vec::new();
    collect_into(table, pid, &mut seen, &mut out);
    out
}

fn collect_into(table: &[ProcessRow], pid: i32, seen: &mut HashSet<i32>, out: &mut Vec<i32>) {
    for row in table.iter().filter(|row| row.ppid == pid && !row.zombie) {
        if seen.insert(row.pid) {
            out.push(row.pid);
            collect_into(table, row.pid, seen, out);
        }
    }
}

/// True while `pid` is in the process table and not a zombie (`isProcessAlive`).
pub fn is_process_alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    if std::path::Path::new("/proc/self/stat").exists() {
        return std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| parse_stat(&stat))
            .is_some_and(|row| !row.zombie);
    }
    process_table()
        .iter()
        .any(|row| row.pid == pid && !row.zombie)
}

/// The process table: `/proc/<pid>/stat` of every process, else `ps`.
pub fn process_table() -> Vec<ProcessRow> {
    if let Ok(entries) = std::fs::read_dir("/proc") {
        let rows: Vec<ProcessRow> = entries
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .bytes()
                    .all(|b| b.is_ascii_digit())
            })
            .filter_map(|entry| std::fs::read_to_string(entry.path().join("stat")).ok())
            .filter_map(|stat| parse_stat(&stat))
            .collect();
        if !rows.is_empty() {
            return rows;
        }
    }
    let spec = zc_rt::child::ChildSpec::new("ps").args([
        "-A", "-o", "pid=", "-o", "ppid=", "-o", "pgid=", "-o", "stat=",
    ]);
    let Ok(output) = zc_rt::child::run_child(
        &spec,
        &zc_rt::CancelToken::new(),
        Some(Duration::from_millis(1_000)),
        &zc_rt::SystemClock::new(),
    ) else {
        return Vec::new();
    };
    output
        .stdout_lossy()
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some(ProcessRow {
                pid: fields.next()?.parse().ok()?,
                ppid: fields.next()?.parse().ok()?,
                pgid: fields.next()?.parse().ok()?,
                zombie: fields.next().is_some_and(|stat| stat.starts_with('Z')),
            })
        })
        .collect()
}

/// One `/proc/<pid>/stat` line: `pid (comm) state ppid pgrp ...` (the command may hold spaces
/// and parentheses; the fields follow the last `)`).
fn parse_stat(stat: &str) -> Option<ProcessRow> {
    let open = stat.find(" (")?;
    let close = stat.rfind(')')?;
    let pid = stat[..open].trim().parse().ok()?;
    let mut fields = stat.get(close + 1..)?.split_whitespace();
    let state = fields.next()?;
    let ppid = fields.next()?.parse().ok()?;
    let pgid = fields.next()?.parse().ok()?;
    Some(ProcessRow {
        pid,
        ppid,
        pgid,
        zombie: state == "Z" || state == "X",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_rt::child::{ChildSpec, spawn_child};

    /// The processes of the process group `group`.
    fn group_members(group: i32) -> Vec<i32> {
        process_table()
            .into_iter()
            .filter(|row| row.pgid == group && !row.zombie)
            .map(|row| row.pid)
            .collect()
    }

    /// Starts `script` under `sh` in its own group and waits until it has `children` children.
    fn start(script: &str, children: usize) -> (zc_rt::child::RunningChild, i32) {
        let child = spawn_child(&ChildSpec::shell(script)).expect("sh starts");
        let pid = i32::try_from(child.pid()).expect("pid");
        let started = Instant::now();
        while collect_descendant_pids(&process_table(), pid).len() < children {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "children never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        (child, pid)
    }

    #[test]
    fn stat_lines_with_odd_commands_parse() {
        assert_eq!(
            parse_stat("4242 (a (b) c) S 17 4242 4242 0 -1"),
            Some(ProcessRow {
                pid: 4242,
                ppid: 17,
                pgid: 4242,
                zombie: false
            })
        );
        assert_eq!(parse_stat("7 (x) Z 1 7").map(|row| row.zombie), Some(true));
        assert_eq!(parse_stat("garbage"), None);
        assert_eq!(unique_pids([3, 0, 3, -1, 4]), vec![3, 4]);
    }

    /// SIGINT ends a plain tree; a tree that ignores SIGINT ends at SIGTERM (after the 250 ms
    /// grace); one that ignores both ends at SIGKILL (after 250 + 750 ms). The process table
    /// shows no member of the group afterwards.
    #[test]
    fn the_sequence_ends_every_process_of_the_tree() {
        // A non-interactive shell starts `&` jobs with SIGINT ignored, so the second case's
        // children need SIGTERM even without the trap.
        let cases = [
            ("exec sleep 30", 0, 0, 250),
            ("trap '' INT; sleep 30 & sleep 30 & wait", 2, 250, 1_000),
            (
                "trap '' INT TERM; sleep 30 & sleep 30 & wait",
                2,
                1_000,
                1_600,
            ),
        ];
        for (script, children, at_least, below) in cases {
            let (child, pid) = start(script, children);
            assert_eq!(group_members(pid).len(), children + 1, "{script}");
            let started = Instant::now();
            assert_eq!(terminate_mcp_stdio_process_tree(pid), Ok(()), "{script}");
            let spent = started.elapsed();
            assert!(
                spent >= Duration::from_millis(at_least) && spent < Duration::from_millis(below),
                "{script}: {spent:?}"
            );
            assert_eq!(group_members(pid), Vec::<i32>::new(), "{script}");
            assert!(!is_process_alive(pid));
            drop(child);
        }
        assert_eq!(terminate_mcp_stdio_process_tree(1), Ok(()));
        assert_eq!(terminate_mcp_stdio_process_tree(0), Ok(()));
    }
}
