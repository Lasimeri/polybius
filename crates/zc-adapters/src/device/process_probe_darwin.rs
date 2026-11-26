//! Port of `apps/zcode-cli/packages/adapters/src/device/process-probe-darwin.ts`: the process
//! table on macOS from one `ps` call. The output format and its column names are declared as
//! pairs, so the two can never drift apart silently.

use super::process_probe_shared::{
    ProcessProbeExecFile, ProcessProbeFailure, ProcessRelation, ProcessRow, is_samplable_pid,
    run_probe_command,
};

const PS_COMMAND: &str = "ps";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DarwinColumn {
    Pid,
    ParentPid,
    RssKb,
    CpuTime,
}

/// The columns and `-o` spec of one `ps` format.
struct PsFormat {
    columns: &'static [DarwinColumn],
    spec: &'static str,
}

const PS_PROCESS_TABLE_FORMAT: PsFormat = PsFormat {
    columns: &[
        DarwinColumn::Pid,
        DarwinColumn::ParentPid,
        DarwinColumn::RssKb,
        DarwinColumn::CpuTime,
    ],
    spec: "pid=,ppid=,rss=,cputime=",
};
const PS_PROCESS_GROUP_FORMAT: PsFormat = PsFormat {
    columns: &[
        DarwinColumn::Pid,
        DarwinColumn::RssKb,
        DarwinColumn::CpuTime,
    ],
    spec: "pid=,rss=,cputime=",
};
const PS_ALL_PROCESSES_FLAG: &str = "-eo";
const PS_FORMAT_FLAG: &str = "-o";
const PS_PROCESS_GROUP_FLAG: &str = "-g";
const SECONDS_PER_MINUTE: f64 = 60.0;
const SECONDS_PER_DAY: f64 = 86_400.0;
const MS_PER_SECOND: f64 = 1_000.0;
/// BSD `cputime` is at most `dd-hh:mm:ss`: at most 3 colon-separated segments.
const MAX_BSD_CLOCK_SEGMENTS: usize = 3;

/// The whole process table (the only external process allowed on macOS is `ps`, at most one
/// call per sample).
pub fn read_darwin_process_table(
    exec_file: &ProcessProbeExecFile,
) -> Result<Vec<ProcessRow>, ProcessProbeFailure> {
    // A tree needs parent pids, and `-p <pids>` only returns the listed processes without their
    // descendants, so the whole table is read once.
    let stdout = run_probe_command(
        exec_file,
        PS_COMMAND,
        &[
            PS_ALL_PROCESSES_FLAG.to_string(),
            PS_PROCESS_TABLE_FORMAT.spec.to_string(),
        ],
        false,
    )?;
    Ok(parse_darwin_rows(&stdout, PS_PROCESS_TABLE_FORMAT.columns))
}

/// The members of a process group.
pub fn read_darwin_process_group(
    exec_file: &ProcessProbeExecFile,
    process_group_id: i64,
) -> Result<Vec<ProcessRow>, ProcessProbeFailure> {
    let stdout = run_probe_command(
        exec_file,
        PS_COMMAND,
        &[
            PS_FORMAT_FLAG.to_string(),
            PS_PROCESS_GROUP_FORMAT.spec.to_string(),
            PS_PROCESS_GROUP_FLAG.to_string(),
            process_group_id.to_string(),
        ],
        false,
    )?;
    Ok(parse_darwin_rows(&stdout, PS_PROCESS_GROUP_FORMAT.columns))
}

fn parse_darwin_rows(stdout: &str, columns: &[DarwinColumn]) -> Vec<ProcessRow> {
    let mut rows = Vec::new();
    for line in stdout
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
    {
        let trimmed = line.trim_matches(zc_json::number::is_js_whitespace);
        let fields: Vec<&str> = trimmed
            .split(zc_json::number::is_js_whitespace)
            .filter(|field| !field.is_empty())
            .collect();
        // `"".split(/\s+/)` is one empty field.
        let field_count = if fields.is_empty() { 1 } else { fields.len() };
        if field_count != columns.len() {
            continue;
        }
        let value = |column: DarwinColumn| {
            columns
                .iter()
                .position(|candidate| *candidate == column)
                .map(|index| fields.get(index).copied().unwrap_or(""))
        };
        let pid = zc_json::number::parse_js_number(value(DarwinColumn::Pid).unwrap_or(""));
        let rss_kb = zc_json::number::parse_js_number(value(DarwinColumn::RssKb).unwrap_or(""));
        let parent_pid = value(DarwinColumn::ParentPid).map(zc_json::number::parse_js_number);
        let cpu_time_ms = parse_bsd_cpu_time_ms(value(DarwinColumn::CpuTime).unwrap_or(""));
        if !is_samplable_pid(pid) || !rss_kb.is_finite() || rss_kb < 0.0 {
            continue;
        }
        if parent_pid.is_some_and(|parent| !zc_json::number::is_integer(parent) || parent < 0.0) {
            continue;
        }
        rows.push(ProcessRow {
            relation: ProcessRelation {
                pid: pid as i64,
                parent_pid: parent_pid.map(|parent| parent as i64),
                cpu_time_ms,
                process_group_id: None,
            },
            rss_kb: rss_kb as i64,
        });
    }
    rows
}

/// BSD `cputime`, shaped `[dd-][hh:]mm:ss[.ff]`.
fn parse_bsd_cpu_time_ms(raw: &str) -> Option<i64> {
    let trimmed = raw.trim_matches(zc_json::number::is_js_whitespace);
    if trimmed.is_empty() {
        return None;
    }
    let dash_index = trimmed.find('-');
    let days = match dash_index {
        None => 0.0,
        Some(index) => zc_json::number::parse_js_number(&trimmed[..index]),
    };
    let clock = match dash_index {
        None => trimmed,
        Some(index) => &trimmed[index + 1..],
    };
    let clock_parts: Vec<&str> = clock.split(':').collect();
    if !days.is_finite() || days < 0.0 || clock_parts.len() > MAX_BSD_CLOCK_SEGMENTS {
        return None;
    }
    let mut seconds = days * SECONDS_PER_DAY;
    for (index, part) in clock_parts.iter().rev().enumerate() {
        let value = zc_json::number::parse_js_number(part);
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        seconds += value * SECONDS_PER_MINUTE.powi(index as i32);
    }
    Some((seconds * MS_PER_SECOND).round() as i64)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::process_probe_shared::{ProcessProbeCommandResult, ProcessProbeExecOptions};
    use super::*;

    #[test]
    fn cputime_forms() {
        assert_eq!(parse_bsd_cpu_time_ms("0:01.50"), Some(1_500));
        assert_eq!(parse_bsd_cpu_time_ms("1:02:03"), Some(3_723_000));
        assert_eq!(parse_bsd_cpu_time_ms("2-00:00:01"), Some(172_801_000));
        assert_eq!(parse_bsd_cpu_time_ms("1:2:3:4"), None);
        assert_eq!(parse_bsd_cpu_time_ms(""), None);
    }

    #[test]
    fn ps_rows_are_parsed_by_their_declared_columns() {
        let exec: ProcessProbeExecFile = Arc::new(
            |_file: &str, args: &[String], _options: &ProcessProbeExecOptions| {
                assert_eq!(args, ["-eo", "pid=,ppid=,rss=,cputime="]);
                ProcessProbeCommandResult {
                    error: None,
                    status: Some(0),
                    stderr: String::new(),
                    stdout: "  1     0  1024   0:01.00\n  42  1  2048 0:00.25\n bad row\n".into(),
                }
            },
        );
        let rows = read_darwin_process_table(&exec).expect("rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].relation.parent_pid, Some(1));
        assert_eq!(rows[1].relation.cpu_time_ms, Some(250));
        assert_eq!(rows[1].rss_kb, 2048);
    }
}
