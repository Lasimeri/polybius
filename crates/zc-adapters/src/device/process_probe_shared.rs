//! Port of `apps/zcode-cli/packages/adapters/src/device/process-probe-shared.ts`: the shared
//! contract and platform-independent helpers of the process probe. Each platform
//! implementation (darwin / linux / win32) has its own file and depends only on this one.
//!
//! Differences from the TypeScript:
//! - `execFile` is a blocking closure ([`ProcessProbeExecFile`]); the default runs the program
//!   through `zc_rt::child::run_child` with the timeout and output cap of the options. Node's
//!   `error` is the failure text; the exit status is `None` where Node reports a non-numeric
//!   code (spawn failure, timeout kill, output cap).
//! - The `ReadonlyMap` of trees is [`ProcessTrees`], pairs in insertion order (the order of the
//!   requested root pids).

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use zc_rt::child::{ChildSpec, run_child};
use zc_rt::{CancelToken, SystemClock};

/// One process sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessProbeSample {
    pub pid: i64,
    pub rss_kb: i64,
    /// The accumulated CPU time since the process started; absent on Windows (not 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_time_ms: Option<i64>,
}

/// The outcome of a probe command.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProcessProbeCommandResult {
    /// Why the command failed, when it did.
    pub error: Option<String>,
    pub status: Option<i32>,
    pub stderr: String,
    pub stdout: String,
}

/// The `execFile` options a probe passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessProbeExecOptions {
    pub max_buffer: usize,
    pub timeout_ms: u64,
    pub windows_hide: bool,
}

/// Runs a probe command.
pub type ProcessProbeExecFile = Arc<
    dyn Fn(&str, &[String], &ProcessProbeExecOptions) -> ProcessProbeCommandResult + Send + Sync,
>;

/// Relation and CPU time of a process; the RSS comes per platform (Linux reads `status` once
/// more).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessRelation {
    pub cpu_time_ms: Option<i64>,
    pub parent_pid: Option<i64>,
    pub pid: i64,
    pub process_group_id: Option<i64>,
}

/// A process table row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessRow {
    pub relation: ProcessRelation,
    pub rss_kb: i64,
}

/// Root pid -> samples of its tree, in the order of the requested roots.
pub type ProcessTrees = Vec<(i64, Vec<ProcessProbeSample>)>;

/// The time bound of one sample.
pub const PROCESS_PROBE_SAMPLE_TIMEOUT_MS: u64 = 1_000;

const PROCESS_PROBE_MAX_BUFFER_BYTES: usize = 8 * 1_024 * 1_024;

/// A failed sample: callers always turn it into "no sample this time" and count consecutive
/// failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessProbeFailure {
    pub message: String,
}

impl std::fmt::Display for ProcessProbeFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProcessProbeFailure {}

/// Expands the process table along parent pids into the tree of each root pid; a root that does
/// not exist is left out.
pub fn group_process_trees(rows: &[ProcessRow], root_pids: &[i64]) -> ProcessTrees {
    let relations: Vec<ProcessRelation> = rows.iter().map(|row| row.relation).collect();
    collect_process_tree_pids(&relations, root_pids)
        .into_iter()
        .map(|(root_pid, tree_pids)| {
            let samples = tree_pids
                .iter()
                .filter_map(|pid| {
                    rows.iter()
                        .find(|row| row.relation.pid == *pid)
                        .map(to_sample)
                })
                .collect();
            (root_pid, samples)
        })
        .collect()
}

/// The member pids of each root's tree (the root included) in depth-first order; a root missing
/// from the table has no tree.
pub fn collect_process_tree_pids(
    relations: &[ProcessRelation],
    root_pids: &[i64],
) -> Vec<(i64, Vec<i64>)> {
    let known_pids: std::collections::HashSet<i64> =
        relations.iter().map(|relation| relation.pid).collect();
    let mut children_by_parent: std::collections::HashMap<i64, Vec<i64>> =
        std::collections::HashMap::new();
    for relation in relations {
        if let Some(parent_pid) = relation.parent_pid {
            children_by_parent
                .entry(parent_pid)
                .or_default()
                .push(relation.pid);
        }
    }
    let mut trees: Vec<(i64, Vec<i64>)> = Vec::new();
    for &root_pid in root_pids {
        if !known_pids.contains(&root_pid) {
            continue;
        }
        let mut tree_pids = Vec::new();
        let mut visited = std::collections::HashSet::new();
        // Depth-first with an explicit stack (children pushed in reverse keep the recursive
        // order); process tables are not trusted to be shallow.
        let mut stack = vec![root_pid];
        while let Some(pid) = stack.pop() {
            if !visited.insert(pid) {
                continue;
            }
            tree_pids.push(pid);
            if let Some(children) = children_by_parent.get(&pid) {
                stack.extend(children.iter().rev());
            }
        }
        // `new Map().set(rootPid, ...)`: a repeated root replaces its earlier tree in place.
        match trees.iter_mut().find(|(existing, _)| *existing == root_pid) {
            Some(entry) => entry.1 = tree_pids,
            None => trees.push((root_pid, tree_pids)),
        }
    }
    trees
}

/// Runs a probe command with the probe's timeout and output cap; a failure or a non-zero exit is
/// a [`ProcessProbeFailure`].
pub fn run_probe_command(
    exec_file: &ProcessProbeExecFile,
    file: &str,
    args: &[String],
    windows_hide: bool,
) -> Result<String, ProcessProbeFailure> {
    let result = exec_file(
        file,
        args,
        &ProcessProbeExecOptions {
            max_buffer: PROCESS_PROBE_MAX_BUFFER_BYTES,
            timeout_ms: PROCESS_PROBE_SAMPLE_TIMEOUT_MS,
            windows_hide,
        },
    );
    if result.error.is_some() || result.status != Some(0) {
        let stderr = result
            .stderr
            .trim_matches(zc_json::number::is_js_whitespace);
        let detail = if stderr.is_empty() {
            result
                .status
                .map_or_else(|| "null".to_string(), |status| status.to_string())
        } else {
            stderr.to_string()
        };
        return Err(ProcessProbeFailure {
            message: format!("{file} \u{91c7}\u{6837}\u{5931}\u{8d25}: {detail}"),
        });
    }
    Ok(result.stdout)
}

/// The sample of a row.
pub fn to_sample(row: &ProcessRow) -> ProcessProbeSample {
    ProcessProbeSample {
        pid: row.relation.pid,
        rss_kb: row.rss_kb,
        cpu_time_ms: row.relation.cpu_time_ms,
    }
}

/// Whether a pid can be sampled (a positive integer).
pub fn is_samplable_pid(pid: f64) -> bool {
    zc_json::number::is_integer(pid) && pid > 0.0
}

/// The default `execFile`: the program with the given timeout and output cap.
pub fn default_probe_exec_file() -> ProcessProbeExecFile {
    Arc::new(
        |file: &str, args: &[String], options: &ProcessProbeExecOptions| {
            let spec = ChildSpec {
                args: args.to_vec(),
                max_output_bytes: options.max_buffer,
                ..ChildSpec::new(file)
            };
            match run_child(
                &spec,
                &CancelToken::new(),
                Some(Duration::from_millis(options.timeout_ms)),
                &SystemClock::new(),
            ) {
                Err(error) => ProcessProbeCommandResult {
                    error: Some(error.to_string()),
                    status: None,
                    stderr: String::new(),
                    stdout: String::new(),
                },
                Ok(output) => {
                    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
                    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
                    let (error, status) = if output.timed_out {
                        (Some("Command timed out".to_string()), None)
                    } else if output.truncated {
                        (Some("stdout maxBuffer length exceeded".to_string()), None)
                    } else {
                        match output.status {
                            Some(0) => (None, Some(0)),
                            Some(code) => (
                                Some(format!("Command failed with exit code {code}")),
                                Some(code),
                            ),
                            None => (Some("Command was killed by a signal".to_string()), None),
                        }
                    };
                    ProcessProbeCommandResult {
                        error,
                        status,
                        stderr,
                        stdout,
                    }
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pid: i64, parent: Option<i64>, rss: i64) -> ProcessRow {
        ProcessRow {
            relation: ProcessRelation {
                pid,
                parent_pid: parent,
                ..Default::default()
            },
            rss_kb: rss,
        }
    }

    #[test]
    fn trees_follow_parent_pids_in_depth_first_order() {
        let rows = [
            row(1, None, 10),
            row(2, Some(1), 20),
            row(3, Some(2), 30),
            row(4, Some(1), 40),
            row(5, Some(9), 50),
        ];
        let trees = group_process_trees(&rows, &[1, 42, 2]);
        assert_eq!(
            trees.iter().map(|(root, _)| *root).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(
            trees[0]
                .1
                .iter()
                .map(|sample| sample.pid)
                .collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        assert_eq!(
            trees[1]
                .1
                .iter()
                .map(|sample| sample.rss_kb)
                .collect::<Vec<_>>(),
            vec![20, 30]
        );
        assert!(is_samplable_pid(3.0) && !is_samplable_pid(0.0) && !is_samplable_pid(1.5));
    }

    #[test]
    fn a_failed_command_names_the_program() {
        let exec: ProcessProbeExecFile = Arc::new(
            |_file: &str, _args: &[String], _options: &ProcessProbeExecOptions| {
                ProcessProbeCommandResult {
                    error: Some("x".into()),
                    status: Some(1),
                    stderr: " boom \n".into(),
                    stdout: String::new(),
                }
            },
        );
        let error = run_probe_command(&exec, "ps", &[], false).expect_err("fails");
        assert_eq!(error.message, "ps \u{91c7}\u{6837}\u{5931}\u{8d25}: boom");
    }
}
