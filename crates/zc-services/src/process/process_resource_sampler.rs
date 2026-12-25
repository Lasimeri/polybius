//! Port of `packages/services/src/process/processResourceSampler.ts` (467 lines): the resource
//! manager's samples of the processes below the host.
//!
//! - The table is read once for each request of the resource manager's window, never on a timer.
//! - The whole machine's table is read, and what lies below the host is given to its owner; which
//!   process belongs to which plugin comes from the command line's `process/childProcesses`.
//! - A processor share is a percentage of the whole machine (100: every logical processor busy),
//!   from the difference of two rounds.
//!
//! NOT PORTED: the reader's branch for win32 (lines 193 to 214, a call of PowerShell); the parser of
//! its output is. This program does not run there.
//!
//! Differences:
//! - A process id, a parent's id or a memory size above u64 makes its line unreadable, and the line
//!   is passed over like any other that cannot be read; the original keeps such a number as a float
//!   (rows `above-u64`). In `VmRSS` such a number counts as 0.
//! - The count of logical processors and the time are handed in; the original's defaults for them
//!   (lines 284 and 285) ask the machine.
//! - The files below `/proc` are read one after the other, not all at once. The answer keeps the
//!   order of the listing, as the original's does.
//! - The walk down the tree keeps its own stack, so that a deep tree cannot end the process. Both
//!   walks end on a table that is no tree: a process is visited once (rows `own-parent` and
//!   `two-that-name-each-other`).
//! - The samples are a list in the order of the table, each process id once, where the original has
//!   a map in that order.
//!
//! No type here has a Debug, and no error is made from a line: a command can hold what a user typed,
//! a workspace's path is the user's.
//!
//! Proven by the 131 rows of lanes/t26/process_sampler_probe.out, `meta` left out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured), all taken over doubles. Read, not probed: the
//! default reader, lister and runner, which no test calls.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use zc_json::number::{is_js_whitespace, parse_js_number};
use zc_libs::{node_os, posix_path};
use zc_regex::JsRegex;
use zc_rt::child::{ChildSpec, run_child};
use zc_rt::{CancelToken, SystemClock};
use zc_shared::errors::SharedError;
use zc_shared::process_names::format_zcode_agent_process_name;
use zc_shared::protocol::{HostResourceUsageProcess, ResourceUsageCategory};
use zc_shared::zcode_protocol::{ZCodeMcpSource, ZCodeProcessChildProcess};

const POSIX_TABLE_TIMEOUT_MS: u64 = 3_000;
const TABLE_MAX_BUFFER_BYTES: usize = 16 * 1024 * 1024;
/// Linux writes utime and stime of `/proc` with USER_HZ = 100, whatever the kernel's HZ is.
const LINUX_CLOCK_TICKS_PER_SECOND: f64 = 100.0;
const WINDOWS_100NS_PER_MS: f64 = 10_000.0;
/// A process that was not seen for this long loses its baseline: its id can be another's by then.
const CPU_BASELINE_TTL_MS: i64 = 60_000;

static DARWIN_LINE: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"^\s*(\d+)\s+(\d+)\s+(\d+)\s+(\S+)\s+(.*)$", "").expect("the pattern is valid")
});
static WINDOWS_LINE: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"^\s*(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s*(.*)$", "").expect("the pattern is valid")
});
static VM_RSS: LazyLock<JsRegex> =
    LazyLock::new(|| JsRegex::new(r"^VmRSS:\s*(\d+)\s*kB", "m").expect("the pattern is valid"));

/// One process of the machine's table.
#[derive(Clone, PartialEq)]
pub struct ProcessResourceRow {
    /// The process id.
    pub pid: u64,
    /// The id of its parent.
    pub ppid: u64,
    /// The resident memory in kB.
    pub rss_kb: u64,
    /// The processor time so far (user and system), in milliseconds.
    pub cpu_time_ms: f64,
    /// The command's name or the path of its file, as the platform gives it.
    pub command: String,
}

/// What `/proc/<pid>/stat` says of a process.
#[derive(Clone, PartialEq)]
pub struct LinuxProcStat {
    /// The process id.
    pub pid: u64,
    /// The id of its parent.
    pub ppid: u64,
    /// The command's name.
    pub command: String,
    /// The processor time so far, in milliseconds.
    pub cpu_time_ms: f64,
}

/// Reads the table of the whole machine once. `None`: it could not be read, this round is left out.
pub type ProcessResourceTableReader =
    Box<dyn Fn(&CancelToken) -> Result<Option<Vec<ProcessResourceRow>>, SharedError> + Send + Sync>;

/// The limits of a started program.
pub struct ExecFileLimits {
    /// The most time, in milliseconds.
    pub timeout_ms: u64,
    /// The most output, in bytes.
    pub max_buffer: usize,
}

/// Runs a program and answers its output; `None` for every failure, a cancellation included.
pub type ExecFile =
    Box<dyn Fn(&str, &[&str], &ExecFileLimits, &CancelToken) -> Option<String> + Send + Sync>;

/// Lists the names in a directory.
pub type ReadDirectory = Box<dyn Fn(&str) -> io::Result<Vec<String>> + Send + Sync>;

/// Reads a file as text.
pub type ReadText = Box<dyn Fn(&str) -> io::Result<String> + Send + Sync>;

fn default_exec_file(
    file: &str,
    args: &[&str],
    limits: &ExecFileLimits,
    cancel: &CancelToken,
) -> Option<String> {
    let spec = ChildSpec::new(file)
        .args(args.iter().copied())
        .max_output(limits.max_buffer);
    let timeout = Duration::from_millis(limits.timeout_ms);
    let output = run_child(&spec, cancel, Some(timeout), &SystemClock::new()).ok()?;
    // Output above the limit is a failure in the original too, not a shorter table.
    (output.success() && !output.truncated).then(|| output.stdout_lossy())
}

fn default_read_directory(path: &str) -> io::Result<Vec<String>> {
    std::fs::read_dir(path)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect()
}

fn default_read_file(path: &str) -> io::Result<String> {
    std::fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// `Math.round`: a half goes up.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `Number(text)` when that is a whole number and not negative.
fn parse_non_negative_integer(text: &str) -> Option<f64> {
    let value = parse_js_number(text);
    (value.is_finite() && value.fract() == 0.0 && value >= 0.0).then_some(value)
}

/// The number as an id or a size; `None` above u64.
fn whole(value: f64) -> Option<u64> {
    // 2 to the power of 64, the first number that does not fit.
    (value < 18_446_744_073_709_551_616.0).then_some(value as u64)
}

fn parse_whole(text: &str) -> Option<u64> {
    parse_non_negative_integer(text).and_then(whole)
}

/// The milliseconds of a `cputime` text of `ps`: `[[dd-]hh:]mm:ss.cc` on macOS, `[dd-]hh:mm:ss` on
/// Linux. `None` when it cannot be read.
pub fn parse_cpu_time_text(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(is_js_whitespace);
    if trimmed.is_empty() {
        return None;
    }
    let (days, clock) = match trimmed.split_once('-') {
        Some((days, clock)) if !days.is_empty() => (parse_non_negative_integer(days)?, clock),
        _ => (0.0, trimmed),
    };
    let parts: Vec<f64> = clock.split(':').map(parse_js_number).collect();
    let (hours, minutes, seconds) = match parts[..] {
        [seconds] => (0.0, 0.0, seconds),
        [minutes, seconds] => (0.0, minutes, seconds),
        [hours, minutes, seconds] => (hours, minutes, seconds),
        _ => return None,
    };
    if ![seconds, minutes, hours]
        .iter()
        .all(|value| value.is_finite() && *value >= 0.0)
    {
        return None;
    }
    Some(js_round(
        (((days * 24.0 + hours) * 60.0 + minutes) * 60.0 + seconds) * 1000.0,
    ))
}

/// The lines of a program's output: the text split at `\n` and at `\r\n`.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n')
        .map(|line| match line.strip_suffix('\n') {
            Some(line) => line.strip_suffix('\r').unwrap_or(line),
            None => line,
        })
}

/// The five groups of a line; `None` when the pattern refuses it.
fn columns<'t>(pattern: &JsRegex, line: &'t str) -> Option<[&'t str; 5]> {
    let found = pattern.captures(line)?;
    let group = |index| found.get(index).map_or("", |group| group.as_str());
    Some([group(1), group(2), group(3), group(4), group(5)])
}

/// The rows of `ps -axo pid=,ppid=,rss=,cputime=,comm=`. A command can hold blanks: it is all that
/// stands behind the fourth column.
pub fn parse_darwin_process_table(stdout: &str) -> Vec<ProcessResourceRow> {
    lines(stdout)
        .filter_map(|line| {
            let [pid, ppid, rss_kb, cpu_time, command] = columns(&DARWIN_LINE, line)?;
            Some(ProcessResourceRow {
                pid: parse_whole(pid).filter(|pid| *pid > 0)?,
                ppid: parse_whole(ppid)?,
                rss_kb: parse_whole(rss_kb)?,
                cpu_time_ms: parse_cpu_time_text(cpu_time)?,
                command: command.trim_matches(is_js_whitespace).to_owned(),
            })
        })
        .collect()
}

/// Reads `/proc/<pid>/stat`. The command stands in brackets and can hold blanks and brackets
/// itself: it ends at the last closing one.
pub fn parse_linux_proc_stat(content: &str) -> Option<LinuxProcStat> {
    let open = content.find('(')?;
    let close = content.rfind(')').filter(|close| *close > open)?;
    let pid = parse_whole(content[..open].trim_matches(is_js_whitespace))?;
    // 0 is the state, 1 the parent, 11 utime and 12 stime (fields 14 and 15 of the file).
    let rest: Vec<&str> = content[close + 1..]
        .split(is_js_whitespace)
        .filter(|field| !field.is_empty())
        .collect();
    let ppid = parse_whole(rest.get(1)?)?;
    let utime = parse_non_negative_integer(rest.get(11)?)?;
    let stime = parse_non_negative_integer(rest.get(12)?)?;
    (pid > 0).then(|| LinuxProcStat {
        pid,
        ppid,
        command: content[open + 1..close].to_owned(),
        cpu_time_ms: js_round((utime + stime) * 1000.0 / LINUX_CLOCK_TICKS_PER_SECOND),
    })
}

/// The resident memory in kB out of `/proc/<pid>/status` (`VmRSS:\t 1234 kB`); 0 for a process
/// without one.
pub fn parse_linux_vm_rss_kb(content: &str) -> u64 {
    VM_RSS
        .captures(content)
        .and_then(|found| parse_whole(found.get(1)?.as_str()))
        .unwrap_or(0)
}

/// The rows of PowerShell: process id, parent's id, working set in bytes, processor time in units
/// of 100 ns, name.
pub fn parse_windows_process_table(stdout: &str) -> Vec<ProcessResourceRow> {
    lines(stdout)
        .filter_map(|line| {
            let [pid, ppid, working_set_bytes, cpu_100ns, command] = columns(&WINDOWS_LINE, line)?;
            let working_set_bytes = parse_non_negative_integer(working_set_bytes)?;
            Some(ProcessResourceRow {
                pid: parse_whole(pid).filter(|pid| *pid > 0)?,
                ppid: parse_whole(ppid)?,
                rss_kb: whole(js_round(working_set_bytes / 1024.0))?,
                cpu_time_ms: parse_non_negative_integer(cpu_100ns)? / WINDOWS_100NS_PER_MS,
                command: command.trim_matches(is_js_whitespace).to_owned(),
            })
        })
        .collect()
}

/// What [`create_process_resource_table_reader`] can be given.
#[derive(Default)]
pub struct CreateProcessResourceTableReaderOptions {
    /// The platform in node's words; by default this program's.
    pub platform: Option<String>,
    /// Runs `ps`; by default as a child process with the caller's token.
    pub exec_file: Option<ExecFile>,
    /// Lists `/proc`.
    pub read_directory: Option<ReadDirectory>,
    /// Reads a file below `/proc`.
    pub read_file: Option<ReadText>,
}

/// Reads the machine's table as the platform has it: `/proc` on Linux, `ps` elsewhere. A failure is
/// `None` (this round is left out), never an error; a token that has fired already is one.
pub fn create_process_resource_table_reader(
    options: CreateProcessResourceTableReaderOptions,
) -> ProcessResourceTableReader {
    let is_linux = match &options.platform {
        Some(platform) => platform == "linux",
        None => node_os::platform() == "linux",
    };
    if is_linux {
        let read_directory = options
            .read_directory
            .unwrap_or_else(|| Box::new(default_read_directory));
        let read_file = options
            .read_file
            .unwrap_or_else(|| Box::new(default_read_file));
        return Box::new(move |cancel| {
            cancel.check()?;
            Ok(read_directory("/proc")
                .ok()
                .map(|entries| read_linux_processes(&entries, &read_file, cancel)))
        });
    }
    let exec_file = options
        .exec_file
        .unwrap_or_else(|| Box::new(default_exec_file));
    Box::new(move |cancel| {
        cancel.check()?;
        let limits = ExecFileLimits {
            timeout_ms: POSIX_TABLE_TIMEOUT_MS,
            max_buffer: TABLE_MAX_BUFFER_BYTES,
        };
        let args = ["-axo", "pid=,ppid=,rss=,cputime=,comm="];
        let stdout = exec_file("ps", &args, &limits, cancel);
        Ok(stdout.map(|stdout| parse_darwin_process_table(&stdout)))
    })
}

/// The processes of a listing of `/proc`. One that has ended since then is passed over; so is
/// everything behind a cancellation, which the caller of the reader sees in its own token.
fn read_linux_processes(
    entries: &[String],
    read_file: &ReadText,
    cancel: &CancelToken,
) -> Vec<ProcessResourceRow> {
    entries
        .iter()
        .filter(|entry| !entry.is_empty() && entry.bytes().all(|byte| byte.is_ascii_digit()))
        .take_while(|_| !cancel.is_cancelled())
        .filter_map(|entry| {
            let stat = read_file(&format!("/proc/{entry}/stat"));
            let status = read_file(&format!("/proc/{entry}/status"));
            let (Ok(stat), Ok(status)) = (stat, status) else {
                return None;
            };
            let parsed = parse_linux_proc_stat(&stat)?;
            Some(ProcessResourceRow {
                pid: parsed.pid,
                ppid: parsed.ppid,
                rss_kb: parse_linux_vm_rss_kb(&status),
                cpu_time_ms: parsed.cpu_time_ms,
                command: parsed.command,
            })
        })
        .collect()
}

/// One process with its share of the machine.
#[derive(Clone, PartialEq)]
pub struct ProcessResourceSample {
    /// The process id.
    pub pid: u64,
    /// The id of its parent.
    pub ppid: u64,
    /// The resident memory in kB.
    pub rss_kb: u64,
    /// The percentage of the whole machine (100 is every logical processor busy); 0 for a process
    /// that is seen for the first time.
    pub cpu_percent: f64,
    /// The command's name or the path of its file.
    pub command: String,
}

/// What [`create_process_resource_sampler`] is given.
pub struct CreateProcessResourceSamplerOptions {
    /// Reads the table.
    pub read_table: ProcessResourceTableReader,
    /// The time in milliseconds.
    pub now: Box<dyn Fn() -> i64 + Send + Sync>,
    /// How many logical processors the machine has; 0 counts as 1.
    pub logical_cpu_count: usize,
}

/// What a process had used when it was last seen.
struct Baseline {
    cpu_time_ms: f64,
    at: i64,
    command: String,
}

/// Takes the samples and keeps what the next round is compared with.
pub struct ProcessResourceSampler {
    options: CreateProcessResourceSamplerOptions,
    baselines: Mutex<HashMap<u64, Baseline>>,
}

impl ProcessResourceSampler {
    /// One round: every process of the table once, in the table's order. `None` when the table
    /// could not be read.
    pub fn sample(
        &self,
        cancel: &CancelToken,
    ) -> Result<Option<Vec<ProcessResourceSample>>, SharedError> {
        let rows = (self.options.read_table)(cancel)?;
        // A table that comes after the window was closed must not change the next one's baselines.
        cancel.check()?;
        let Some(rows) = rows else {
            return Ok(None);
        };
        let at = (self.options.now)();
        let mut baselines = self
            .baselines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut places: HashMap<u64, usize> = HashMap::new();
        let mut samples: Vec<ProcessResourceSample> = Vec::new();
        for row in rows {
            // Another command, or less processor time than before: the id is a new process's.
            let baseline = baselines.get(&row.pid).filter(|baseline| {
                baseline.command == row.command
                    && row.cpu_time_ms >= baseline.cpu_time_ms
                    && at > baseline.at
            });
            let cpu_percent = baseline.map_or(0.0, |baseline| {
                let elapsed_ms = (at - baseline.at) as f64;
                let processors = self.options.logical_cpu_count.max(1) as f64;
                (row.cpu_time_ms - baseline.cpu_time_ms) / elapsed_ms * 100.0 / processors
            });
            baselines.insert(
                row.pid,
                Baseline {
                    cpu_time_ms: row.cpu_time_ms,
                    at,
                    command: row.command.clone(),
                },
            );
            let sample = ProcessResourceSample {
                pid: row.pid,
                ppid: row.ppid,
                rss_kb: row.rss_kb,
                cpu_percent: round_percent(cpu_percent).clamp(0.0, 100.0),
                command: row.command,
            };
            match places.get(&row.pid) {
                Some(place) => samples[*place] = sample,
                None => {
                    places.insert(row.pid, samples.len());
                    samples.push(sample);
                }
            }
        }
        baselines.retain(|pid, baseline| {
            places.contains_key(pid) || at - baseline.at <= CPU_BASELINE_TTL_MS
        });
        Ok(Some(samples))
    }
}

/// Makes a sampler without any baseline.
pub fn create_process_resource_sampler(
    options: CreateProcessResourceSamplerOptions,
) -> ProcessResourceSampler {
    ProcessResourceSampler {
        options,
        baselines: Mutex::default(),
    }
}

/// One digit behind the point.
fn round_percent(value: f64) -> f64 {
    if value.is_finite() {
        js_round(value * 10.0) / 10.0
    } else {
        0.0
    }
}

/// An agent that the host has started.
pub struct HostResourceUsageAgent {
    /// The process id.
    pub pid: u64,
    /// The provider.
    pub provider: String,
    /// The workspace.
    pub workspace_path: String,
    /// What the command line answers to `process/childProcesses`; empty when that request failed,
    /// and everything below the agent then belongs to the command line.
    pub children: Vec<ZCodeProcessChildProcess>,
}

/// What [`attribute_host_process_tree`] is given.
pub struct AttributeHostProcessTreeOptions<'a> {
    /// The processes, each id once.
    pub samples: &'a [ProcessResourceSample],
    /// The host's process id.
    pub host_pid: u64,
    /// The agents of the host.
    pub agents: &'a [HostResourceUsageAgent],
    /// The processes of built-in plugins that the host manages itself: process id and plugin.
    pub builtin_plugin_pids: &'a [(u64, String)],
}

/// Whom a process belongs to.
#[derive(Clone, Copy)]
enum Owner<'a> {
    Agent(&'a HostResourceUsageAgent),
    Mcp(&'a ZCodeProcessChildProcess),
    Builtin(&'a str),
}

/// The name of a command's file without its directory and without `.exe`.
fn command_display_name(command: &str) -> String {
    let trimmed = command.trim_matches(is_js_whitespace);
    let base = posix_path::basename(trimmed, None);
    let stem = base
        .len()
        .checked_sub(4)
        .and_then(|at| base.split_at_checked(at))
        .filter(|(_, end)| end.eq_ignore_ascii_case(".exe"))
        .map_or(base.as_str(), |(stem, _)| stem);
    [stem, trimmed, "process"]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_default()
        .to_owned()
}

fn owner_to_row(
    owner: Option<Owner<'_>>,
    sample: &ProcessResourceSample,
    is_owner_root: bool,
) -> HostResourceUsageProcess {
    let command_name = || command_display_name(&sample.command);
    let (name, category, group_key, group_label) = match owner {
        None => (
            command_name(),
            ResourceUsageCategory::Base,
            "host".to_owned(),
            "host",
        ),
        Some(Owner::Agent(agent)) => (
            if is_owner_root {
                format_zcode_agent_process_name(&agent.provider, Some(&agent.workspace_path))
            } else {
                command_name()
            },
            ResourceUsageCategory::Base,
            "cli".to_owned(),
            "cli",
        ),
        Some(Owner::Builtin(plugin_name)) => (
            command_name(),
            ResourceUsageCategory::BuiltinPlugin,
            plugin_name.to_owned(),
            plugin_name,
        ),
        Some(Owner::Mcp(child)) => {
            let label = child.plugin_name.as_ref().unwrap_or(&child.server_name);
            (
                if is_owner_root {
                    child.server_name.clone()
                } else {
                    command_name()
                },
                // The plugins of the official market are the built-in ones; every other plugin and
                // every server of the user's own is a community plugin.
                if child.mcp_source == ZCodeMcpSource::Builtin {
                    ResourceUsageCategory::BuiltinPlugin
                } else {
                    ResourceUsageCategory::CommunityPlugin
                },
                format!("{}:{label}", child.mcp_source.as_str()),
                label.as_str(),
            )
        }
    };
    HostResourceUsageProcess {
        pid: sample.pid,
        name,
        category,
        group_key,
        group_label: group_label.to_owned(),
        cpu_percent: sample.cpu_percent,
        memory_bytes: sample.rss_kb.saturating_mul(1024),
    }
}

/// The processes below the host, each with its nearest known ancestor as its owner: the root of an
/// MCP server gives its plugin, an agent the group `cli`, nobody the group `host`. The host itself
/// is not among them.
pub fn attribute_host_process_tree(
    options: &AttributeHostProcessTreeOptions<'_>,
) -> Vec<HostResourceUsageProcess> {
    let mut samples: HashMap<u64, &ProcessResourceSample> = HashMap::new();
    let mut children_by_parent: HashMap<u64, Vec<u64>> = HashMap::new();
    for sample in options.samples {
        samples.insert(sample.pid, sample);
        children_by_parent
            .entry(sample.ppid)
            .or_default()
            .push(sample.pid);
    }

    // The later owner of an id wins; the ids keep the order in which they were first named.
    let mut owners: HashMap<u64, Owner<'_>> = HashMap::new();
    let mut owner_pids: Vec<u64> = Vec::new();
    let agents = options.agents.iter().flat_map(|agent| {
        let children = agent.children.iter();
        std::iter::once((agent.pid, Owner::Agent(agent)))
            .chain(children.map(|child| (child.pid, Owner::Mcp(child))))
    });
    let builtin = options.builtin_plugin_pids.iter();
    let builtin = builtin.map(|(pid, plugin_name)| (*pid, Owner::Builtin(plugin_name)));
    for (pid, owner) in agents.chain(builtin) {
        if owners.insert(pid, owner).is_none() {
            owner_pids.push(pid);
        }
    }

    let mut rows = Vec::new();
    let mut visited = HashSet::from([options.host_pid]);
    let mut visit = |root: u64, owner: Option<Owner<'_>>, visited: &mut HashSet<u64>| {
        // Each entry: a process, how many of its children are done, whom they inherit.
        let mut stack = vec![(root, 0, owner)];
        while let Some((pid, done, inherited)) = stack.last_mut() {
            let children = children_by_parent.get(pid);
            let Some(child) = children.and_then(|children| children.get(*done)).copied() else {
                stack.pop();
                continue;
            };
            *done += 1;
            let inherited = *inherited;
            if !visited.insert(child) {
                continue;
            }
            let root_owner = owners.get(&child).copied();
            let owner = root_owner.or(inherited);
            rows.push(owner_to_row(owner, samples[&child], root_owner.is_some()));
            stack.push((child, 0, owner));
        }
    };
    visit(options.host_pid, None, &mut visited);

    // A known process that is not below the host (its parent has ended and it was given to another)
    // is added all the same.
    let mut outside = Vec::new();
    for pid in owner_pids {
        let Some(sample) = samples.get(&pid) else {
            continue;
        };
        if visited.insert(pid) {
            let owner = owners.get(&pid).copied();
            outside.push(owner_to_row(owner, sample, true));
            visit(pid, owner, &mut visited);
        }
    }

    rows.append(&mut outside);
    rows.sort_by_key(|row| row.pid);
    rows
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_rt::CancelReason;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/process_sampler_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            // serde_json can miss the last digit of a long number; this reader does not.
            .map(|line| zc_json::js_parse::js_json_parse(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("a text")
    }

    fn whole(value: &Value) -> u64 {
        value.as_u64().expect("a whole number")
    }

    fn list(value: &Value) -> &[Value] {
        value.as_array().expect("a list")
    }

    /// A number of the record; one that is not finite stands there as a text.
    fn number(value: &Value) -> f64 {
        match value {
            Value::String(text) => text.parse().expect("a number as a text"),
            other => other.as_f64().expect("a number"),
        }
    }

    /// The number as a u64, `None` above it. The record's reader keeps a whole number above 2 to
    /// the power of 53 as a float.
    fn fitting(value: &Value) -> Option<u64> {
        value.as_u64().or_else(|| {
            let digits = format!("{:.0}", value.as_f64()?);
            digits.parse().ok()
        })
    }

    /// A process of the record; `None` for one whose numbers do not fit in u64.
    fn process(row: &Value) -> Option<ProcessResourceRow> {
        Some(ProcessResourceRow {
            pid: fitting(&row["pid"])?,
            ppid: fitting(&row["ppid"])?,
            rss_kb: fitting(&row["rssKb"])?,
            cpu_time_ms: number(&row["cpuTimeMs"]),
            command: text(&row["command"]).to_owned(),
        })
    }

    fn table(rows: &Value) -> Vec<ProcessResourceRow> {
        list(rows).iter().filter_map(process).collect()
    }

    fn sample(row: &Value) -> ProcessResourceSample {
        ProcessResourceSample {
            pid: whole(&row["pid"]),
            ppid: whole(&row["ppid"]),
            rss_kb: whole(&row["rssKb"]),
            cpu_percent: number(&row["cpuPercent"]),
            command: text(&row["command"]).to_owned(),
        }
    }

    #[test]
    fn a_processor_time_is_read_as_the_original_reads_it() {
        for row in rows("cpu", 36) {
            let expected = Some(&row["value"]).filter(|value| !value.is_null());
            let got = parse_cpu_time_text(text(&row["text"]));
            assert!(got == expected.map(number), "{}", row["text"]);
        }
    }

    #[test]
    fn the_tables_of_ps_and_of_powershell() {
        let mut left_out = 0;
        for (kind, count, parse) in [
            (
                "darwin",
                16,
                parse_darwin_process_table as fn(&str) -> Vec<ProcessResourceRow>,
            ),
            ("windows", 9, parse_windows_process_table),
        ] {
            for row in rows(kind, count) {
                let expected = table(&row["table"]);
                left_out += list(&row["table"]).len() - expected.len();
                let same = parse(text(&row["text"])) == expected;
                assert!(same, "{kind} {}", row["name"]);
            }
        }
        // Three lines of ps and one of PowerShell hold a number above u64.
        assert_eq!(left_out, 4);
    }

    #[test]
    fn the_two_files_of_a_process_below_proc() {
        for row in rows("stat", 19) {
            let value = &row["value"];
            let expected = value.as_object().and_then(|_| {
                Some(LinuxProcStat {
                    pid: value["pid"].as_u64()?,
                    ppid: value["ppid"].as_u64()?,
                    command: text(&value["command"]).to_owned(),
                    cpu_time_ms: number(&value["cpuTimeMs"]),
                })
            });
            let same = parse_linux_proc_stat(text(&row["text"])) == expected;
            assert!(same, "{}", row["name"]);
        }
        for row in rows("rss", 10) {
            let expected = row["value"].as_u64().unwrap_or(0);
            let same = parse_linux_vm_rss_kb(text(&row["text"])) == expected;
            assert!(same, "{}", row["name"]);
        }
    }

    /// The lister, the file reader and the runner are doubles: no program is started, `/proc` is
    /// not read.
    #[test]
    fn the_table_is_read_as_the_platform_has_it() {
        for row in rows("reader", 14) {
            let name = row["name"].clone();
            let row = Arc::new(row);
            let cancel = CancelToken::new();
            if row["cancel"] == "before" {
                cancel.cancel(CancelReason::User);
            }
            let calls = Arc::new(Mutex::new(Vec::new()));
            let note = {
                let (row, cancel, calls) = (Arc::clone(&row), cancel.clone(), Arc::clone(&calls));
                Arc::new(move |call: Value| {
                    let mut calls = calls.lock().expect("one thread");
                    calls.push(call);
                    if row["cancel"] == calls.len() {
                        cancel.cancel(CancelReason::User);
                    }
                })
            };
            let refused = || io::Error::other("refused");
            let read =
                create_process_resource_table_reader(CreateProcessResourceTableReaderOptions {
                    platform: Some(text(&row["platform"]).to_owned()),
                    exec_file: Some(Box::new({
                        let (row, note, own) =
                            (Arc::clone(&row), Arc::clone(&note), cancel.clone());
                        move |file, args, limits, token| {
                            // The token is the caller's: what fires it fires the other.
                            let same = token.is_cancelled() == own.is_cancelled();
                            let limits = json!({
                                "timeout": limits.timeout_ms, "maxBuffer": limits.max_buffer,
                            });
                            note(json!(["run", file, args, limits, same]));
                            row["stdout"].as_str().map(str::to_owned)
                        }
                    })),
                    read_directory: Some(Box::new({
                        let (row, note) = (Arc::clone(&row), Arc::clone(&note));
                        move |path| {
                            note(json!(["list", path]));
                            let entries = row["entries"].as_array().ok_or_else(refused)?;
                            Ok(entries.iter().map(|name| text(name).to_owned()).collect())
                        }
                    })),
                    read_file: Some(Box::new({
                        let (row, note) = (Arc::clone(&row), Arc::clone(&note));
                        move |path| {
                            note(json!(["read", path]));
                            let content = row["files"][path].as_str().ok_or_else(refused)?;
                            Ok(content.to_owned())
                        }
                    })),
                });
            let answer = &row["answer"];
            let same = match read(&cancel) {
                Ok(Some(got)) => answer["value"].is_array() && got == table(&answer["value"]),
                Ok(None) => answer["error"].is_null() && answer["value"].is_null(),
                Err(error) => error.is_cancelled() && answer["error"] == "AbortError",
            };
            assert!(same, "{name}");
            assert!(
                json!(*calls.lock().expect("one thread")) == row["calls"],
                "{name}"
            );
        }
    }

    /// The reader over the machine itself can be made; it is not called here.
    #[test]
    fn the_default_reader_is_made_and_not_called() {
        for platform in [None, Some("darwin".to_owned())] {
            drop(create_process_resource_table_reader(
                CreateProcessResourceTableReaderOptions {
                    platform,
                    ..Default::default()
                },
            ));
        }
    }

    #[test]
    fn the_share_of_the_machine_is_the_difference_of_two_rounds() {
        for row in rows("sampler", 13) {
            let name = &row["name"];
            let step = Arc::new(Mutex::new(Value::Null));
            let sampler = create_process_resource_sampler(CreateProcessResourceSamplerOptions {
                read_table: Box::new({
                    let step = Arc::clone(&step);
                    move |token| {
                        let step = step.lock().expect("one thread");
                        if step["cancel"] == true {
                            token.cancel(CancelReason::User);
                        }
                        Ok(step["table"].is_array().then(|| table(&step["table"])))
                    }
                }),
                now: Box::new({
                    let step = Arc::clone(&step);
                    move || {
                        step.lock().expect("one thread")["now"]
                            .as_i64()
                            .expect("a time")
                    }
                }),
                logical_cpu_count: usize::try_from(whole(&row["cpus"])).expect("a count"),
            });
            for (at, answer) in list(&row["answers"]).iter().enumerate() {
                *step.lock().expect("one thread") = row["steps"][at].clone();
                let same = match sampler.sample(&CancelToken::new()) {
                    Ok(Some(got)) => {
                        answer["value"].is_array()
                            && got
                                == list(&answer["value"])
                                    .iter()
                                    .map(sample)
                                    .collect::<Vec<_>>()
                    }
                    Ok(None) => answer["error"].is_null() && answer["value"].is_null(),
                    Err(error) => error.is_cancelled() && answer["error"] == "AbortError",
                };
                assert!(same, "{name}, round {at}");
            }
        }
    }

    /// Runs `work` on a thread of its own and fails when it does not end.
    fn within_ten_seconds<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || sender.send(work()));
        receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("the walk ends")
    }

    #[test]
    fn every_process_below_the_host_has_the_nearest_known_owner() {
        for row in rows("attribute", 14) {
            let name = row["name"].clone();
            let expected: Vec<HostResourceUsageProcess> =
                serde_json::from_value(row["answer"].clone()).expect("the shared shape");
            let got = within_ten_seconds(move || {
                let samples: Vec<_> = list(&row["samples"]).iter().map(sample).collect();
                let agents: Vec<_> = list(&row["agents"])
                    .iter()
                    .map(|agent| HostResourceUsageAgent {
                        pid: whole(&agent["pid"]),
                        provider: text(&agent["provider"]).to_owned(),
                        workspace_path: text(&agent["workspacePath"]).to_owned(),
                        children: serde_json::from_value(agent["children"].clone())
                            .expect("the shared shape"),
                    })
                    .collect();
                let builtin: Vec<_> = list(&row["builtin"])
                    .iter()
                    .map(|pair| (whole(&pair[0]), text(&pair[1]).to_owned()))
                    .collect();
                attribute_host_process_tree(&AttributeHostProcessTreeOptions {
                    samples: &samples,
                    host_pid: whole(&row["hostPid"]),
                    agents: &agents,
                    builtin_plugin_pids: &builtin,
                })
            });
            assert!(got == expected, "{name}");
        }
    }

    #[test]
    fn a_deep_tree_does_not_end_the_process() {
        let count = within_ten_seconds(|| {
            let samples: Vec<_> = (1..=200_000)
                .map(|pid| ProcessResourceSample {
                    pid,
                    ppid: pid - 1,
                    rss_kb: u64::MAX,
                    cpu_percent: 0.0,
                    command: "alpha".to_owned(),
                })
                .collect();
            attribute_host_process_tree(&AttributeHostProcessTreeOptions {
                samples: &samples,
                host_pid: 1,
                agents: &[],
                builtin_plugin_pids: &[],
            })
            .len()
        });
        assert_eq!(count, 199_999);
    }
}
