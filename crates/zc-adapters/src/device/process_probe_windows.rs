//! Port of `apps/zcode-cli/packages/adapters/src/device/process-probe-windows.ts`: process
//! memory on Windows from one `tasklist` call.
//!
//! The only external process allowed on Windows is `tasklist`, one call for every process's
//! memory. Windows management script hosts are forbidden (see the performance red line of the
//! spec): the historical incident started such a heavy process every few seconds and slowed the
//! user's machine noticeably. tasklist has neither parent pids nor accumulated CPU time, so only
//! the RSS of the directly requested processes is returned.

use std::collections::HashSet;

use super::process_probe_shared::{
    ProcessProbeExecFile, ProcessProbeFailure, ProcessProbeSample, run_probe_command,
};

/// The RSS of the requested pids.
pub fn read_windows_process_memory(
    exec_file: &ProcessProbeExecFile,
    pids: &[i64],
) -> Result<Vec<ProcessProbeSample>, ProcessProbeFailure> {
    let stdout = run_probe_command(
        exec_file,
        "tasklist",
        &["/FO".to_string(), "CSV".to_string(), "/NH".to_string()],
        true,
    )?;
    let wanted: HashSet<i64> = pids.iter().copied().collect();
    let mut samples = Vec::new();
    for line in stdout
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
    {
        let fields = parse_csv_fields(line);
        let pid = zc_json::number::parse_js_number(fields.get(1).map_or("", String::as_str));
        if !zc_json::number::is_integer(pid) || !wanted.contains(&(pid as i64)) {
            continue;
        }
        let memory_digits: String = fields
            .get(4)
            .map_or("", String::as_str)
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        if memory_digits.is_empty() {
            continue;
        }
        let rss_kb = zc_json::number::parse_js_number(&memory_digits);
        if !rss_kb.is_finite() || rss_kb < 0.0 {
            continue;
        }
        samples.push(ProcessProbeSample {
            pid: pid as i64,
            rss_kb: rss_kb as i64,
            cpu_time_ms: None,
        });
    }
    Ok(samples)
}

/// The quoted fields of a CSV line (`""` inside a field is one quote).
fn parse_csv_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut field = String::new();
        let mut closed = false;
        while let Some(c) = chars.next() {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    closed = true;
                    break;
                }
            } else {
                field.push(c);
            }
        }
        if closed {
            fields.push(field);
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::process_probe_shared::{ProcessProbeCommandResult, ProcessProbeExecOptions};
    use super::*;

    #[test]
    fn tasklist_rows_give_the_requested_pids() {
        let exec: ProcessProbeExecFile = Arc::new(
            |file: &str, args: &[String], options: &ProcessProbeExecOptions| {
                assert_eq!(file, "tasklist");
                assert_eq!(args, ["/FO", "CSV", "/NH"]);
                assert!(options.windows_hide);
                ProcessProbeCommandResult {
                error: None,
                status: Some(0),
                stderr: String::new(),
                stdout: "\"node.exe\",\"1234\",\"Console\",\"1\",\"12,345 K\"\r\n\"a\"\"b.exe\",\"99\",\"Services\",\"0\",\"8 K\"\r\n".into(),
            }
            },
        );
        let samples = read_windows_process_memory(&exec, &[1234, 5]).expect("samples");
        assert_eq!(
            samples,
            vec![ProcessProbeSample {
                pid: 1234,
                rss_kb: 12345,
                cpu_time_ms: None
            }]
        );
        assert_eq!(
            parse_csv_fields("\"a\"\"b\",\"c\""),
            vec!["a\"b".to_string(), "c".to_string()]
        );
    }
}
