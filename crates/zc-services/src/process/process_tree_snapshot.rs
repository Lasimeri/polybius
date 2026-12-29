//! Port of `packages/services/src/process/processTreeSnapshot.ts` (344 lines): which processes
//! belong to a child, read once from the system's process table.
//!
//! The table comes from `ps`, with the original's fixed arguments. On linux the start time of each
//! process is then read from field 22 of `/proc/<pid>/stat`, in ticks since the boot: `ps` tells
//! only seconds, and a process id that is used again within one second would pass for the old
//! process. On darwin the command column is part of the start time for the same reason.
//!
//! NOT PORTED, the lines for win32, where this program does not run: 10 to 13, 50 to 72, 101 to 138
//! (a call of PowerShell), the win32 halves of 141 and 263, and 310 to 344.
//! [`capture_exited_root_descendants_snapshot`] gives the original's answer everywhere else: none.
//!
//! THE PROGRAM, ITS ENVIRONMENT, THE CLOCK AND THE READER OF `/proc` ARE HANDED IN
//! ([`ProcessTreeSources`]). NOT TESTED: the real halves, [`PsProgram`] and [`ProcStatReader`]; no
//! test starts a program or reads `/proc`. An identity's text depends on the program and the
//! environment (the wording of `lstart` follows the locale), so two captures that are compared come
//! from the same sources; this file parses no date.
//!
//! Limits and cancellation:
//! - The program has 1,000 ms, on the clock that is handed in, and ends with the caller's token too.
//!   The end is the end of its whole process group.
//! - A cancellation is `Err(Cancelled)` and no warning. The token is asked before the program, after
//!   it, and before each read of `/proc`.
//! - The output is kept up to 1 MiB, the default of `maxBuffer` by node's documentation, not probed:
//!   a probe starts no program. More than that is a failure, never half a table.
//!
//! This file starts no thread and holds no lock. The threads of a run are `run_child`'s, joined
//! before it returns, but for the waiter of a child that does not end after SIGKILL
//! (crates/zc-rt/src/child.rs, lines 1065 to 1074).
//!
//! What the rows show of the original and the port keeps:
//! - A process id is any text that JavaScript reads as a whole number: `0x14`, `2.1e1`, `+22`,
//!   `23.0` (row `line-other-forms`).
//! - A process id that stands twice in the table keeps its first place and its last value (rows
//!   `pid-twice-in-the-table`).
//! - A wide character directly behind the last bracket of a stat text, with a blank after it, drops
//!   the process: the original cuts through its pair of units (row
//!   `stat-wide-character-behind-the-bracket`).
//! - A program that another signal than SIGTERM or SIGKILL ended is reported with `status=unknown`
//!   (row `run-ended-by-interrupt`).
//!
//! Differences:
//! - A process id, a parent or a group above u32 makes its line unreadable, and the line is passed
//!   over as a negative one is (rows `line-above-u32` and `line-negative`); the original keeps the
//!   number.
//! - A program that ignores SIGTERM gets SIGKILL two seconds later, so a call can outlast its limit
//!   by that. The original sends SIGTERM alone and waits (read, not probed).
//! - The walk down the tree is a loop, so that a deep tree cannot end this process. It visits a
//!   process once, also in a table that is no tree (rows `own-parent`, `two-that-name-each-other`).
//! - The original takes a `ChildProcess` and reads its `pid` alone; here the id is handed in.
//! - A failed run is reported by its code; the original logs the whole error, with the arguments.
//!
//! The bytes of the output and of a stat text become text as node's utf8 reading does it: what is
//! not valid becomes U+FFFD.
//!
//! NO DEBUG: [`ProcessTableRun`] (its output holds command lines on darwin), [`PsProgram`] (an
//! environment) and [`ProcessTreeSources`], which holds one.
//!
//! Proven by 93 rows of lanes/t26/process_tree_snapshot_probe.out and 2 rows of
//! lanes/t26/process_tree_snapshot_two_probe.out, which stand for a void row of the first record
//! and the case behind it (node 26.15.0; 24.14.0, which the original pins, is not measured), all
//! taken over doubles.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::Arc;
use std::time::Duration;

use zc_json::number::{is_js_whitespace, parse_js_number};
use zc_libs::fsx::io_error_code;
use zc_rt::child::{ChildOutput, ChildSpec, run_child};
use zc_rt::{CancelToken, Clock, RtError};
use zc_shared::errors::SharedError;

use super::process_tree_types::{
    ProcessIdentity, ProcessTreeSnapshot, ProcessTreeTerminatorOptions,
};

const PROCESS_LOOKUP_TIMEOUT_MS: u64 = 1_000;
const PROCESS_TABLE_MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const LINUX_ARGS: [&str; 2] = ["-eo", "pid=,ppid=,pgid=,lstart="];
const DARWIN_ARGS: [&str; 2] = ["-axo", "pid=,ppid=,pgid=,lstart=,command="];
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

/// Lines 87 and 95: the descendants of the runtime could not be queried (query of the process
/// table).
const LOOKUP_FAILED: &str = "\u{67e5}\u{8be2} runtime \u{540e}\u{4ee3}\u{8fdb}\u{7a0b}\u{5931}\u{8d25}\u{ff08}\u{8fdb}\u{7a0b}\u{8868}\u{67e5}\u{8be2}\u{ff09}";
/// Line 91: the same, the process table took too long.
const LOOKUP_ENDED: &str = "\u{67e5}\u{8be2} runtime \u{540e}\u{4ee3}\u{8fdb}\u{7a0b}\u{5931}\u{8d25}\u{ff08}\u{8fdb}\u{7a0b}\u{8868}\u{8d85}\u{65f6}\u{ff09}";

/// The system whose process table is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessTreePlatform {
    /// Start times come from `/proc`.
    Linux,
    /// Start times are those of `ps`, followed by the command line.
    Darwin,
}

/// The limits of one run of the table program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessTableLimits {
    /// The most time, in milliseconds.
    pub timeout_ms: u64,
    /// The most output, in bytes; more than that is the failure `ENOBUFS`.
    pub max_output_bytes: usize,
}

/// How a run of the table program ended.
pub struct ProcessTableRun {
    /// The code of a failure to start or to stay within the limits.
    pub error_code: Option<String>,
    /// The number of the signal that ended the program.
    pub signal: Option<i32>,
    /// The exit status.
    pub status: Option<i32>,
    /// What the program wrote.
    pub stdout: String,
}

/// Runs the program that prints the process table.
pub trait ProcessTableProgram: Send + Sync {
    /// Runs it once with these arguments and waits for its end. `Err` is a cancellation; every
    /// failure of the program is part of the answer.
    fn run(
        &self,
        args: &[&str],
        limits: &ProcessTableLimits,
        cancel: &CancelToken,
    ) -> Result<ProcessTableRun, SharedError>;
}

/// Reads what linux tells of one process.
pub trait ProcessStatReader: Send + Sync {
    /// The content of `/proc/<pid>/stat`.
    fn read(&self, pid: u32) -> io::Result<Vec<u8>>;
}

/// The real `ps`. No test runs it.
pub struct PsProgram {
    /// The program's path.
    pub program: String,
    /// Its whole environment; nothing is inherited.
    pub environment: Vec<(String, String)>,
    /// The clock of the limit of time.
    pub clock: Arc<dyn Clock>,
}

impl ProcessTableProgram for PsProgram {
    fn run(
        &self,
        args: &[&str],
        limits: &ProcessTableLimits,
        cancel: &CancelToken,
    ) -> Result<ProcessTableRun, SharedError> {
        let mut spec = ChildSpec::new(self.program.as_str())
            .args(args.iter().copied())
            .clear_env()
            .max_output(limits.max_output_bytes);
        for (name, value) in &self.environment {
            spec = spec.env(name.as_str(), value.as_str());
        }
        let limit = Duration::from_millis(limits.timeout_ms);
        let output = run_child(&spec, cancel, Some(limit), self.clock.as_ref());
        // A run that the token ended answers `Ok` with what was written so far.
        cancel.check()?;
        Ok(match output {
            Ok(output) => run_of_output(&output),
            Err(error) => ProcessTableRun {
                error_code: Some(start_failure_code(&error)),
                signal: None,
                status: None,
                stdout: String::new(),
            },
        })
    }
}

/// The real `/proc`. No test reads it.
pub struct ProcStatReader;

impl ProcessStatReader for ProcStatReader {
    fn read(&self, pid: u32) -> io::Result<Vec<u8>> {
        std::fs::read(format!("/proc/{pid}/stat"))
    }
}

/// Where the process table comes from.
#[derive(Clone)]
pub struct ProcessTreeSources {
    /// The system.
    pub platform: ProcessTreePlatform,
    /// The program that prints the table.
    pub table: Arc<dyn ProcessTableProgram>,
    /// The second read, used on linux alone.
    pub stat: Arc<dyn ProcessStatReader>,
}

fn run_of_output(output: &ChildOutput) -> ProcessTableRun {
    let error_code = if output.timed_out {
        Some("ETIMEDOUT".to_string())
    } else if output.truncated {
        Some("ENOBUFS".to_string())
    } else {
        None
    };
    ProcessTableRun {
        error_code,
        signal: output.signal,
        status: output.status,
        stdout: output.stdout_lossy(),
    }
}

fn start_failure_code(error: &RtError) -> String {
    let RtError::Io(error) = error else {
        return "UNKNOWN".to_string();
    };
    match (io_error_code(error), error.raw_os_error()) {
        (Some(code), _) => code.to_string(),
        (None, Some(number)) => format!("errno {number}"),
        (None, None) => "UNKNOWN".to_string(),
    }
}

fn warn(options: &ProcessTreeTerminatorOptions, args: &[&str]) {
    if let Some(log) = &options.log {
        log.warn(options.trace_id.as_deref(), args);
    }
}

/// `text.trim().split(/\s+/)`; an empty text has no field here, which reads the same.
fn fields(text: &str) -> Vec<&str> {
    text.split(is_js_whitespace)
        .filter(|field| !field.is_empty())
        .collect()
}

fn parse_non_negative_integer(text: Option<&&str>) -> Option<u32> {
    let value = parse_js_number(text?);
    let whole = value.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&value);
    whole.then_some(value as u32)
}

fn parse_positive_integer(text: Option<&&str>) -> Option<u32> {
    parse_non_negative_integer(text).filter(|value| *value > 0)
}

fn parse_posix_process_line(line: &str, include_command: bool) -> Option<ProcessIdentity> {
    let fields = fields(line);
    let pid = parse_positive_integer(fields.first())?;
    let parent_pid = parse_non_negative_integer(fields.get(1))?;
    let process_group_id = parse_positive_integer(fields.get(2))?;
    let (started, command) = fields[3..].split_at(fields.len().min(8) - 3);
    let started = started.join(" ");
    let start_time = if include_command {
        format!("{started}|command:{}", command.join(" "))
    } else {
        started
    };
    if start_time.is_empty() {
        return None;
    }
    Some(ProcessIdentity {
        parent_pid,
        pid,
        process_group_id: Some(process_group_id),
        start_time,
    })
}

fn read_process_list(
    sources: &ProcessTreeSources,
    options: &ProcessTreeTerminatorOptions,
    cancel: &CancelToken,
) -> Result<Vec<ProcessIdentity>, SharedError> {
    cancel.check()?;
    let include_command = sources.platform == ProcessTreePlatform::Darwin;
    let args = if include_command {
        DARWIN_ARGS
    } else {
        LINUX_ARGS
    };
    let limits = ProcessTableLimits {
        timeout_ms: PROCESS_LOOKUP_TIMEOUT_MS,
        max_output_bytes: PROCESS_TABLE_MAX_OUTPUT_BYTES,
    };
    let run = sources.table.run(&args, &limits, cancel)?;
    cancel.check()?;
    if let Some(code) = &run.error_code {
        let failure = format!("spawnSync ps {code}");
        warn(options, &[&format!("{LOOKUP_FAILED}:"), &failure]);
        return Ok(Vec::new());
    }
    let signal = match run.signal {
        Some(SIGTERM) => Some("SIGTERM"),
        Some(SIGKILL) => Some("SIGKILL"),
        _ => None,
    };
    if let Some(signal) = signal {
        warn(options, &[&format!("{LOOKUP_ENDED} signal={signal}")]);
        return Ok(Vec::new());
    }
    if run.status != Some(0) || run.stdout.is_empty() {
        let status = run
            .status
            .map_or_else(|| "unknown".to_string(), |status| status.to_string());
        warn(options, &[&format!("{LOOKUP_FAILED} status={status}")]);
        return Ok(Vec::new());
    }
    Ok(run
        .stdout
        .split('\n')
        .filter_map(|line| parse_posix_process_line(line, include_command))
        .collect())
}

/// The identity with its start in ticks; none when the process is gone or is another by now.
fn refine_linux_process_identity(
    identity: &ProcessIdentity,
    stat: &dyn ProcessStatReader,
) -> Option<ProcessIdentity> {
    let bytes = stat.read(identity.pid).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // The name of a program can hold blanks and brackets: the fields begin behind the last one.
    let behind = &text[text.rfind(')')? + 1..];
    // The original passes over one more UTF-16 unit. Of a wide character that is one half, and the
    // other half stays in front of the fields: here the whole character does.
    let behind = match behind.chars().next() {
        Some(first) if first.len_utf16() == 1 => &behind[first.len_utf8()..],
        _ => behind,
    };
    let fields = fields(behind);
    let parent_pid = parse_non_negative_integer(fields.get(1))?;
    let process_group_id = parse_positive_integer(fields.get(2))?;
    let ticks = fields.get(19)?;
    // A process id that changed hands between the two reads must not become a mixed identity.
    if parent_pid != identity.parent_pid || Some(process_group_id) != identity.process_group_id {
        return None;
    }
    Some(ProcessIdentity {
        start_time: format!("linux-ticks:{ticks}"),
        ..identity.clone()
    })
}

fn refine_process_identities(
    identities: Vec<ProcessIdentity>,
    sources: &ProcessTreeSources,
    cancel: &CancelToken,
) -> Result<Vec<ProcessIdentity>, SharedError> {
    if sources.platform != ProcessTreePlatform::Linux {
        return Ok(identities);
    }
    let mut refined = Vec::with_capacity(identities.len());
    for identity in &identities {
        cancel.check()?;
        refined.extend(refine_linux_process_identity(
            identity,
            sources.stat.as_ref(),
        ));
    }
    Ok(refined)
}

/// Everything below the root: a child, then all that is below it, then the next child.
fn collect_descendant_identities(
    root_pid: u32,
    identities: &[ProcessIdentity],
) -> Vec<&ProcessIdentity> {
    let mut children: HashMap<u32, Vec<&ProcessIdentity>> = HashMap::new();
    for identity in identities {
        children
            .entry(identity.parent_pid)
            .or_default()
            .push(identity);
    }
    let mut descendants = Vec::new();
    let mut seen = HashSet::from([root_pid]);
    // The processes whose children are being visited, each with the number of its next child.
    let mut open = vec![(root_pid, 0_usize)];
    while let Some((pid, next)) = open.last_mut() {
        let Some(child) = children.get(pid).and_then(|below| below.get(*next)) else {
            open.pop();
            continue;
        };
        *next += 1;
        if seen.insert(child.pid) {
            descendants.push(*child);
            open.push((child.pid, 0));
        }
    }
    descendants
}

fn snapshot_of(root_pid: u32, identities: Vec<ProcessIdentity>) -> ProcessTreeSnapshot {
    ProcessTreeSnapshot {
        root_pid,
        descendant_pids: identities
            .iter()
            .map(|identity| identity.pid)
            .filter(|pid| *pid != root_pid)
            .collect(),
        identities,
        identity_verification: None,
    }
}

/// Which of these processes still run as the same processes.
pub fn filter_current_process_identities(
    identities: &[ProcessIdentity],
    sources: &ProcessTreeSources,
    options: &ProcessTreeTerminatorOptions,
    cancel: &CancelToken,
) -> Result<Vec<ProcessIdentity>, SharedError> {
    if identities.is_empty() {
        return Ok(Vec::new());
    }
    let tracked: HashSet<u32> = identities.iter().map(|identity| identity.pid).collect();
    let mut table = read_process_list(sources, options, cancel)?;
    table.retain(|identity| tracked.contains(&identity.pid));
    let current: HashMap<u32, ProcessIdentity> = refine_process_identities(table, sources, cancel)?
        .into_iter()
        .map(|identity| (identity.pid, identity))
        .collect();
    Ok(identities
        .iter()
        .filter(|identity| {
            current.get(&identity.pid).is_some_and(|now| {
                now.start_time == identity.start_time
                    && (identity.process_group_id.is_none()
                        || now.process_group_id == identity.process_group_id)
            })
        })
        .cloned()
        .collect())
}

/// The child and everything that belongs to it.
///
/// None when the child has no process id or its own identity cannot be read: half a snapshot would
/// let a later cleanup claim the tree of another process that got the same id.
pub fn capture_process_tree_snapshot(
    child_pid: Option<u32>,
    sources: &ProcessTreeSources,
    options: &ProcessTreeTerminatorOptions,
    cancel: &CancelToken,
) -> Result<Option<ProcessTreeSnapshot>, SharedError> {
    let Some(child_pid) = child_pid else {
        return Ok(None);
    };
    let table = read_process_list(sources, options, cancel)?;
    let Some(root) = table.iter().find(|identity| identity.pid == child_pid) else {
        return Ok(None);
    };
    // A detached child leads a group of its own. When it ends during the scan its children get
    // another parent, and only the group still tells whose they are. The group counts only where
    // its id is the child's, so that the host's own group never enters the snapshot.
    let group = table.iter().filter(|identity| {
        root.process_group_id == Some(child_pid) && identity.process_group_id == Some(child_pid)
    });
    let mut places: HashMap<u32, usize> = HashMap::new();
    let mut candidates: Vec<ProcessIdentity> = Vec::new();
    for identity in std::iter::once(root)
        .chain(collect_descendant_identities(child_pid, &table))
        .chain(group)
    {
        let place = *places.entry(identity.pid).or_insert(candidates.len());
        if place == candidates.len() {
            candidates.push(identity.clone());
        } else {
            candidates[place] = identity.clone();
        }
    }
    let identities = refine_process_identities(candidates, sources, cancel)?;
    if !identities.iter().any(|identity| identity.pid == child_pid) {
        return Ok(None);
    }
    Ok(Some(snapshot_of(child_pid, identities)))
}

/// Everything in a process group, also when its leader is gone: the kernel keeps the id of the
/// group until its last member ends. Asked only when a child is cleaned up.
pub fn capture_process_group_snapshot(
    process_group_id: u32,
    sources: &ProcessTreeSources,
    options: &ProcessTreeTerminatorOptions,
    cancel: &CancelToken,
) -> Result<Option<ProcessTreeSnapshot>, SharedError> {
    if process_group_id == 0 {
        return Ok(None);
    }
    let mut table = read_process_list(sources, options, cancel)?;
    table.retain(|identity| identity.process_group_id == Some(process_group_id));
    let identities = refine_process_identities(table, sources, cancel)?;
    if identities.is_empty() {
        return Ok(None);
    }
    Ok(Some(snapshot_of(process_group_id, identities)))
}

/// What a root that has ended left behind. Only win32 keeps the id of a parent that is gone, so
/// there is no answer here.
pub fn capture_exited_root_descendants_snapshot() -> Option<ProcessTreeSnapshot> {
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::Value;
    use zc_rt::CancelReason;

    use super::super::process_tree_types::ProcessTreeTerminatorLogger;
    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/process_tree_snapshot_probe.out");
    const SECOND_RECORD: &str =
        include_str!("../../../../lanes/t26/process_tree_snapshot_two_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let read = |record: &str| -> Vec<Value> {
            record
                .lines()
                .map(|line| zc_json::js_parse::js_json_parse(line).expect("a row is JSON"))
                .filter(|row| row["kind"] == kind)
                .collect()
        };
        // The first record's row `run-blank-output` of the filter is void: it holds the call of the
        // case behind it, `no-options`. Both cases were taken again into the second record.
        let is_in_the_second = |row: &Value| {
            (kind == "filter" && row["name"] == "run-blank-output") || kind == "silent"
        };
        let mut first = read(RECORD);
        first.retain(|row| !is_in_the_second(row));
        let rows: Vec<Value> = first.into_iter().chain(read(SECOND_RECORD)).collect();
        assert_eq!(rows.len(), count, "rows of the kind {kind}");
        rows
    }

    fn number(value: &Value) -> u32 {
        value.as_f64().expect("a number") as u32
    }

    fn text(value: &Value) -> String {
        value.as_str().unwrap_or_default().to_string()
    }

    fn identity_of(value: &Value) -> ProcessIdentity {
        ProcessIdentity {
            parent_pid: number(&value["parentPid"]),
            pid: number(&value["pid"]),
            process_group_id: value.get("processGroupId").map(number),
            start_time: text(&value["startTime"]),
        }
    }

    fn identities_of(value: &Value) -> Vec<ProcessIdentity> {
        let values = value.as_array().expect("a list");
        values.iter().map(identity_of).collect()
    }

    fn snapshot_of_row(value: &Value) -> Option<ProcessTreeSnapshot> {
        (!value.is_null()).then(|| ProcessTreeSnapshot {
            root_pid: number(&value["rootPid"]),
            descendant_pids: value["descendantPids"]
                .as_array()
                .expect("a list")
                .iter()
                .map(number)
                .collect(),
            identities: identities_of(&value["identities"]),
            identity_verification: None,
        })
    }

    fn run_of_row(run: &Value) -> ProcessTableRun {
        ProcessTableRun {
            error_code: run["error"]["code"].as_str().map(str::to_string),
            signal: run["signal"].as_str().map(|name| match name {
                "SIGTERM" => 15,
                "SIGKILL" => 9,
                _ => 2,
            }),
            status: match run.get("status") {
                None => Some(0),
                Some(status) => status.as_f64().map(|status| status as i32),
            },
            stdout: text(&run["stdout"]),
        }
    }

    type OnCall = Box<dyn Fn(usize) + Send + Sync>;

    struct TableDouble {
        run: Value,
        calls: Mutex<Vec<(Vec<String>, ProcessTableLimits)>>,
        during: OnCall,
    }

    impl ProcessTableProgram for TableDouble {
        fn run(
            &self,
            args: &[&str],
            limits: &ProcessTableLimits,
            _cancel: &CancelToken,
        ) -> Result<ProcessTableRun, SharedError> {
            let mut calls = self.calls.lock().expect("no test panics here");
            calls.push((args.iter().map(ToString::to_string).collect(), *limits));
            (self.during)(calls.len());
            Ok(run_of_row(&self.run))
        }
    }

    struct StatDouble {
        texts: HashMap<u32, Vec<u8>>,
        reads: Mutex<Vec<u32>>,
        during: OnCall,
    }

    impl ProcessStatReader for StatDouble {
        fn read(&self, pid: u32) -> io::Result<Vec<u8>> {
            let mut reads = self.reads.lock().expect("no test panics here");
            reads.push(pid);
            (self.during)(reads.len());
            let bytes = self.texts.get(&pid).cloned();
            bytes.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }
    }

    #[derive(Default)]
    struct LogDouble(Mutex<Vec<(Option<String>, Vec<String>)>>);

    impl ProcessTreeTerminatorLogger for LogDouble {
        fn warn(&self, trace_id: Option<&str>, args: &[&str]) {
            let args = args.iter().map(ToString::to_string).collect();
            let mut warnings = self.0.lock().expect("no test panics here");
            warnings.push((trace_id.map(str::to_string), args));
        }
    }

    struct World {
        table: Arc<TableDouble>,
        stat: Arc<StatDouble>,
        log: Arc<LogDouble>,
        sources: ProcessTreeSources,
        options: ProcessTreeTerminatorOptions,
    }

    impl World {
        fn new(row: &Value, during_table: OnCall, during_stat: OnCall) -> World {
            let texts = row["stats"].as_object().map_or_else(HashMap::new, |texts| {
                texts
                    .iter()
                    .filter_map(|(pid, value)| {
                        let pid = pid.parse().ok()?;
                        Some((pid, text(value).into_bytes()))
                    })
                    .collect()
            });
            let table = Arc::new(TableDouble {
                run: row["run"].clone(),
                calls: Mutex::default(),
                during: during_table,
            });
            let stat = Arc::new(StatDouble {
                texts,
                reads: Mutex::default(),
                during: during_stat,
            });
            let log = Arc::new(LogDouble::default());
            World {
                sources: ProcessTreeSources {
                    platform: if row["platform"] == "darwin" {
                        ProcessTreePlatform::Darwin
                    } else {
                        ProcessTreePlatform::Linux
                    },
                    table: table.clone(),
                    stat: stat.clone(),
                },
                options: ProcessTreeTerminatorOptions {
                    trace_id: Some("trace-1".to_string()),
                    log: Some(log.clone()),
                    ..ProcessTreeTerminatorOptions::default()
                },
                table,
                stat,
                log,
            }
        }

        fn quiet(row: &Value) -> World {
            World::new(row, Box::new(|_| {}), Box::new(|_| {}))
        }

        fn counts(&self) -> (usize, usize, usize) {
            (
                self.table.calls.lock().expect("no test panics here").len(),
                self.stat.reads.lock().expect("no test panics here").len(),
                self.log.0.lock().expect("no test panics here").len(),
            )
        }

        /// What this world saw against what the row's doubles saw; the names of what differs.
        fn differences(&self, row: &Value) -> Vec<&'static str> {
            let mut names = Vec::new();
            let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
            let calls = self.table.calls.lock().expect("no test panics here");
            let expected: Vec<(Vec<String>, u64)> = list(&row["programs"])
                .iter()
                .map(|call| {
                    let args = list(&call["args"]).iter().map(text).collect();
                    (args, u64::from(number(&call["options"]["timeout"])))
                })
                .collect();
            let seen: Vec<(Vec<String>, u64)> = calls
                .iter()
                .map(|(args, limits)| (args.clone(), limits.timeout_ms))
                .collect();
            if seen != expected {
                names.push("programs");
            }
            let reads = self.stat.reads.lock().expect("no test panics here");
            let paths: Vec<String> = reads
                .iter()
                .map(|pid| format!("/proc/{pid}/stat"))
                .collect();
            let expected: Vec<String> = list(&row["reads"])
                .iter()
                .map(|read| text(&read[0]))
                .collect();
            if paths != expected {
                names.push("reads");
            }
            let warnings = self.log.0.lock().expect("no test panics here");
            let expected: Vec<(Option<String>, Vec<String>)> = list(&row["warnings"])
                .iter()
                .map(|warning| {
                    let args = list(&warning["args"])
                        .iter()
                        .map(|arg| text(arg.get("error").unwrap_or(arg)))
                        .collect();
                    (Some(text(&warning["traceId"])), args)
                })
                .collect();
            if *warnings != expected {
                names.push("warnings");
            }
            names
        }
    }

    fn check(kind: &str, count: usize, same_answer: impl Fn(&World, &Value) -> bool) {
        let mut failed = Vec::new();
        for row in rows(kind, count) {
            let world = World::quiet(&row);
            let answer_is_the_same = same_answer(&world, &row);
            let mut names = world.differences(&row);
            if !answer_is_the_same {
                names.push("answer");
            }
            if !names.is_empty() {
                failed.push(format!("{}: {}", text(&row["name"]), names.join(", ")));
            }
        }
        assert!(failed.is_empty(), "{kind} rows that differ: {failed:#?}");
    }

    fn capture_tree(world: &World, child: Option<u32>) -> Option<ProcessTreeSnapshot> {
        capture_process_tree_snapshot(child, &world.sources, &world.options, &CancelToken::new())
            .unwrap_or_else(|_| panic!("a run without a cancellation has an answer"))
    }

    fn capture_group(world: &World, group: u32) -> Option<ProcessTreeSnapshot> {
        capture_process_group_snapshot(group, &world.sources, &world.options, &CancelToken::new())
            .unwrap_or_else(|_| panic!("a run without a cancellation has an answer"))
    }

    #[test]
    fn a_tree_is_captured_as_the_original_captures_it() {
        check("tree", 45, |world, row| {
            let child = &row["input"]["child"];
            let child = (!child.is_null()).then(|| number(child));
            capture_tree(world, child) == snapshot_of_row(&row["answer"])
        });
    }

    #[test]
    fn a_group_is_captured_as_the_original_captures_it() {
        check("group", 26, |world, row| {
            capture_group(world, number(&row["input"]["group"])) == snapshot_of_row(&row["answer"])
        });
    }

    #[test]
    fn identities_are_filtered_as_the_original_filters_them() {
        check("filter", 20, |world, row| {
            let asked = identities_of(&row["input"]["identities"]);
            filter_current_process_identities(
                &asked,
                &world.sources,
                &world.options,
                &CancelToken::new(),
            )
            .is_ok_and(|answer| answer == identities_of(&row["answer"]))
        });
    }

    #[test]
    fn a_process_id_above_u32_makes_its_line_unreadable() {
        let row = &rows("difference", 1)[0];
        let answer = capture_group(&World::quiet(row), 7).expect("one process is left");
        assert_eq!(answer.descendant_pids, [20]);
    }

    #[test]
    fn an_exited_root_has_no_answer_outside_win32() {
        for row in rows("exited", 2) {
            let expected = snapshot_of_row(&row["answer"]);
            assert!(capture_exited_root_descendants_snapshot() == expected);
        }
    }

    #[test]
    fn a_failure_without_a_logger_is_silent() {
        let row = &rows("silent", 1)[0];
        let mut world = World::quiet(row);
        world.options = ProcessTreeTerminatorOptions::default();
        assert!(capture_tree(&world, Some(50)) == snapshot_of_row(&row["answer"]));
        assert_eq!(world.differences(row), Vec::<&str>::new());
    }

    #[test]
    fn the_program_gets_the_bound_of_its_output() {
        let world = World::quiet(&rows("tree", 45)[0]);
        capture_tree(&world, Some(50));
        let calls = world.table.calls.lock().expect("no test panics here");
        assert_eq!(calls[0].1.max_output_bytes, 1_048_576);
    }

    #[test]
    fn the_end_of_a_run_is_told_as_node_tells_it() {
        let output = |timed_out, truncated| ChildOutput {
            status: None,
            signal: Some(15),
            stdout: b"1 0 1 \xff".to_vec(),
            stderr: Vec::new(),
            truncated,
            timed_out,
        };
        let code = |timed_out, truncated| run_of_output(&output(timed_out, truncated)).error_code;
        assert_eq!(code(true, false).as_deref(), Some("ETIMEDOUT"), "time");
        assert_eq!(code(false, true).as_deref(), Some("ENOBUFS"), "bound");
        assert_eq!(code(false, false), None, "neither");
        let run = run_of_output(&output(false, false));
        assert_eq!((run.status, run.signal), (None, Some(15)));
        assert!(run.stdout == "1 0 1 \u{fffd}", "the output is read as utf8");
        let failure =
            |number| start_failure_code(&RtError::Io(io::Error::from_raw_os_error(number)));
        assert_eq!(failure(2), "ENOENT");
        assert_eq!(failure(24), "errno 24");
        assert_eq!(start_failure_code(&RtError::Closed), "UNKNOWN");
    }

    #[test]
    fn a_name_that_is_not_utf8_leaves_the_fields_readable() {
        let row = serde_json::json!({ "run": { "stdout": "20 1 20 Mon\n" } });
        let mut world = World::quiet(&row);
        world.sources.stat = Arc::new(StatDouble {
            texts: HashMap::from([(
                20,
                b"20 (\xff\xfe) S 1 20 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 777 20".to_vec(),
            )]),
            reads: Mutex::default(),
            during: Box::new(|_| {}),
        });
        let answer = capture_tree(&world, Some(20)).expect("the process is there");
        assert!(answer.identities[0].start_time == "linux-ticks:777");
    }

    #[test]
    fn a_tree_of_a_hundred_thousand_levels_is_walked() {
        let table: String = (1..=100_000_u32)
            .map(|pid| format!("{pid} {} 7 Mon\n", pid - 1))
            .collect();
        let row = serde_json::json!({ "platform": "darwin", "run": { "stdout": table } });
        let answer = capture_tree(&World::quiet(&row), Some(1)).expect("the root is there");
        assert_eq!(answer.descendant_pids.len(), 99_999);
        assert_eq!(answer.descendant_pids.last(), Some(&100_000));
    }

    #[test]
    fn a_cancellation_is_no_failure_wherever_it_comes() {
        let plain = &rows("tree", 45)[0];
        let failed = serde_json::json!({ "run": { "status": null, "signal": "SIGTERM" } });
        // The case, its row, the call of the program and the read that cancel, what is seen by then.
        let cases = [
            ("before the program", plain, 0, 0, (0, 0, 0)),
            ("during the program", plain, 1, 0, (1, 0, 0)),
            ("during a program that then fails", &failed, 1, 0, (1, 0, 0)),
            ("in the second read", plain, 0, 2, (1, 2, 0)),
        ];
        for (name, row, at_call, at_read, seen) in cases {
            let cancel = CancelToken::new();
            let at = |wanted: usize| -> OnCall {
                let cancel = cancel.clone();
                Box::new(move |count| {
                    if count == wanted {
                        cancel.cancel(CancelReason::User);
                    }
                })
            };
            let world = World::new(row, at(at_call), at(at_read));
            if at_call == 0 && at_read == 0 {
                cancel.cancel(CancelReason::User);
            }
            let answer =
                capture_process_tree_snapshot(Some(50), &world.sources, &world.options, &cancel);
            assert!(
                answer.is_err_and(|error| error.is_cancelled()),
                "{name}: no cancellation"
            );
            assert_eq!(world.counts(), seen, "{name}: calls, reads, warnings");
        }
    }
}
