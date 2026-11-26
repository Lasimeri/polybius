//! Port of `apps/zcode-cli/packages/adapters/src/device/process-probe-linux.ts`: process trees
//! and groups on Linux from `/proc`, without starting any process.
//!
//! The batches of `/proc` reads are read one after the other here (the TypeScript reads a batch
//! concurrently); the expiry check still runs before every batch.

use std::collections::{HashMap, HashSet};

use super::process_probe_shared::{
    ProcessProbeFailure, ProcessProbeSample, ProcessRelation, ProcessRow, ProcessTrees,
    collect_process_tree_pids, is_samplable_pid, to_sample,
};

/// Linux `USER_HZ`: the unit of utime/stime in `/proc/<pid>/stat`, 100 on every supported
/// platform.
const LINUX_CLOCK_TICKS_PER_SECOND: f64 = 100.0;
const MS_PER_SECOND: f64 = 1_000.0;
/// `/proc` is read in batches: once a sample is judged expired no further batch starts.
const PROC_READ_BATCH_SIZE: usize = 64;

/// The `/proc` access of a sample.
pub struct LinuxProcReaders<'a> {
    pub list_proc_directory: &'a (dyn Fn() -> std::io::Result<Vec<String>> + Send + Sync),
    pub read_proc_file: &'a (dyn Fn(&str) -> std::io::Result<String> + Send + Sync),
    /// Whether this sample has expired; when true the remaining reads stop and the sample has
    /// no result.
    pub is_expired: Option<&'a (dyn Fn() -> bool + Send + Sync)>,
}

/// Two passes over `/proc`: every `stat` for parent pid, process group and CPU time, then only
/// the `status` `VmRSS` of the pids in the requested trees.
pub fn sample_linux_process_trees(
    readers: &LinuxProcReaders<'_>,
    root_pids: &[i64],
) -> Result<ProcessTrees, ProcessProbeFailure> {
    let relations = read_linux_process_relations(readers)?;
    let relation_by_pid: HashMap<i64, ProcessRelation> = relations
        .iter()
        .map(|relation| (relation.pid, *relation))
        .collect();
    let tree_pids_by_root = collect_process_tree_pids(&relations, root_pids);
    let all_pids: Vec<i64> = tree_pids_by_root
        .iter()
        .flat_map(|(_, pids)| pids.iter().copied())
        .collect();
    let rss_by_pid = read_linux_rss_kb(readers, &all_pids)?;
    Ok(tree_pids_by_root
        .into_iter()
        .map(|(root_pid, tree_pids)| {
            (
                root_pid,
                build_linux_samples(&tree_pids, &relation_by_pid, &rss_by_pid),
            )
        })
        .collect())
}

/// The members of a process group.
pub fn sample_linux_process_group(
    readers: &LinuxProcReaders<'_>,
    process_group_id: i64,
) -> Result<Vec<ProcessProbeSample>, ProcessProbeFailure> {
    let relations = read_linux_process_relations(readers)?;
    let members: Vec<ProcessRelation> = relations
        .into_iter()
        .filter(|relation| relation.process_group_id == Some(process_group_id))
        .collect();
    let pids: Vec<i64> = members.iter().map(|relation| relation.pid).collect();
    let rss_by_pid = read_linux_rss_kb(readers, &pids)?;
    let relation_by_pid: HashMap<i64, ProcessRelation> = members
        .iter()
        .map(|relation| (relation.pid, *relation))
        .collect();
    Ok(build_linux_samples(&pids, &relation_by_pid, &rss_by_pid))
}

fn build_linux_samples(
    pids: &[i64],
    relation_by_pid: &HashMap<i64, ProcessRelation>,
    rss_by_pid: &HashMap<i64, i64>,
) -> Vec<ProcessProbeSample> {
    pids.iter()
        .filter_map(|pid| {
            // A process that exited between the two passes has no status any more; it is skipped
            // and the other samples are returned.
            let relation = relation_by_pid.get(pid)?;
            let rss_kb = rss_by_pid.get(pid)?;
            Some(to_sample(&ProcessRow {
                relation: *relation,
                rss_kb: *rss_kb,
            }))
        })
        .collect()
}

fn read_linux_process_relations(
    readers: &LinuxProcReaders<'_>,
) -> Result<Vec<ProcessRelation>, ProcessProbeFailure> {
    let entries = (readers.list_proc_directory)().map_err(|error| ProcessProbeFailure {
        message: format!("/proc \u{4e0d}\u{53ef}\u{8bfb}: {error}"),
    })?;
    let pids: Vec<i64> = entries
        .iter()
        .map(|entry| zc_json::number::parse_js_number(entry))
        .filter(|pid| is_samplable_pid(*pid))
        .map(|pid| pid as i64)
        .collect();
    read_proc_in_batches(readers, &pids, |pid| {
        // A pid whose read fails (usually it just exited) is skipped, the sample goes on.
        let stat = (readers.read_proc_file)(&format!("/proc/{pid}/stat")).ok()?;
        let (cpu_time_ms, parent_pid, process_group_id) = parse_linux_stat(&stat)?;
        Some(ProcessRelation {
            pid,
            cpu_time_ms: Some(cpu_time_ms),
            parent_pid: Some(parent_pid),
            process_group_id: Some(process_group_id),
        })
    })
}

fn read_linux_rss_kb(
    readers: &LinuxProcReaders<'_>,
    pids: &[i64],
) -> Result<HashMap<i64, i64>, ProcessProbeFailure> {
    let mut seen = HashSet::new();
    let unique: Vec<i64> = pids
        .iter()
        .copied()
        .filter(|pid| seen.insert(*pid))
        .collect();
    let entries = read_proc_in_batches(readers, &unique, |pid| {
        let status = (readers.read_proc_file)(&format!("/proc/{pid}/status")).ok()?;
        parse_linux_vm_rss_kb(&status).map(|rss_kb| (pid, rss_kb))
    })?;
    Ok(entries.into_iter().collect())
}

/// Reads `/proc` in batches, checking the expiry before each; an expired sample stops the scan
/// and has no result.
fn read_proc_in_batches<T>(
    readers: &LinuxProcReaders<'_>,
    pids: &[i64],
    read: impl Fn(i64) -> Option<T>,
) -> Result<Vec<T>, ProcessProbeFailure> {
    let mut collected = Vec::new();
    for batch in pids.chunks(PROC_READ_BATCH_SIZE) {
        if readers.is_expired.is_some_and(|is_expired| is_expired()) {
            return Err(ProcessProbeFailure {
                message: "/proc \u{626b}\u{63cf}\u{8d85}\u{65f6}".to_string(),
            });
        }
        collected.extend(batch.iter().filter_map(|pid| read(*pid)));
    }
    Ok(collected)
}

/// The comm field may contain spaces and parentheses, so the split is at the last `)`.
fn parse_linux_stat(stat: &str) -> Option<(i64, i64, i64)> {
    let comm_end = stat.rfind(')')?;
    let fields: Vec<&str> = stat[comm_end + 1..]
        .trim_matches(zc_json::number::is_js_whitespace)
        .split(zc_json::number::is_js_whitespace)
        .filter(|field| !field.is_empty())
        .collect();
    let field =
        |index: usize| zc_json::number::parse_js_number(fields.get(index).copied().unwrap_or("x"));
    // After the split fields[0] is the state (stat field 3), so ppid = 1, pgrp = 2, utime = 11,
    // stime = 12.
    let parent_pid = field(1);
    let process_group_id = field(2);
    let utime_ticks = field(11);
    let stime_ticks = field(12);
    if !zc_json::number::is_integer(parent_pid)
        || parent_pid < 0.0
        || !zc_json::number::is_integer(process_group_id)
    {
        return None;
    }
    if !utime_ticks.is_finite() || !stime_ticks.is_finite() {
        return None;
    }
    Some((
        (((utime_ticks + stime_ticks) / LINUX_CLOCK_TICKS_PER_SECOND) * MS_PER_SECOND).round()
            as i64,
        parent_pid as i64,
        process_group_id as i64,
    ))
}

/// `/^VmRSS:\s+(\d+)\s*kB$/mu` over the lines of `status`.
fn parse_linux_vm_rss_kb(status: &str) -> Option<i64> {
    let is_space = zc_json::number::is_js_whitespace;
    status.split('\n').find_map(|line| {
        let rest = line.strip_prefix("VmRSS:")?;
        let digits_start = rest.trim_start_matches(is_space);
        if digits_start.len() == rest.len() {
            return None;
        }
        let digits_len = digits_start.bytes().take_while(u8::is_ascii_digit).count();
        if digits_len == 0 {
            return None;
        }
        let (digits, tail) = digits_start.split_at(digits_len);
        if tail.trim_start_matches(is_space) != "kB" {
            return None;
        }
        let rss_kb = zc_json::number::parse_js_number(digits);
        rss_kb.is_finite().then_some(rss_kb as i64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_and_status_parsing() {
        let stat =
            "1234 (my (odd) proc) S 1 1234 1234 0 -1 4194304 100 0 0 0 250 50 0 0 20 0 1 0 100 0 0";
        assert_eq!(parse_linux_stat(stat), Some((3_000, 1, 1234)));
        assert_eq!(parse_linux_stat("no paren"), None);
        assert_eq!(
            parse_linux_vm_rss_kb("Name:\tx\nVmRSS:\t   2048 kB\nThreads:\t1\n"),
            Some(2048)
        );
        assert_eq!(parse_linux_vm_rss_kb("VmRSS: 12 MB\n"), None);
    }

    #[test]
    fn trees_and_groups_from_fake_proc() {
        let list = || -> std::io::Result<Vec<String>> {
            Ok(vec!["1".into(), "2".into(), "3".into(), "self".into()])
        };
        let read = |path: &str| -> std::io::Result<String> {
            Ok(match path {
                "/proc/1/stat" => "1 (init) S 0 1 1 0 0 0 0 0 0 0 100 0".into(),
                "/proc/2/stat" => "2 (a) S 1 2 2 0 0 0 0 0 0 0 10 10".into(),
                "/proc/3/stat" => "3 (b) S 2 2 2 0 0 0 0 0 0 0 0 0".into(),
                "/proc/1/status" => "VmRSS:\t100 kB\n".into(),
                "/proc/2/status" => "VmRSS:\t200 kB\n".into(),
                _ => return Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
            })
        };
        let readers = LinuxProcReaders {
            list_proc_directory: &list,
            read_proc_file: &read,
            is_expired: None,
        };
        let trees = sample_linux_process_trees(&readers, &[2]).expect("trees");
        assert_eq!(
            trees,
            vec![(
                2,
                vec![ProcessProbeSample {
                    pid: 2,
                    rss_kb: 200,
                    cpu_time_ms: Some(200)
                }]
            )]
        );
        let group = sample_linux_process_group(&readers, 2).expect("group");
        assert_eq!(group.len(), 1, "pid 3 has no status and is skipped");
        let expired = || true;
        let readers = LinuxProcReaders {
            is_expired: Some(&expired),
            ..readers
        };
        assert!(sample_linux_process_trees(&readers, &[1]).is_err());
    }
}
