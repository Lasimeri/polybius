//! Port of `packages/services/src/process/windowsProcessListAsync.ts` (207 lines), but for its win32
//! branches: the table of processes of a Windows system, and whether a process is still the one it
//! was.
//!
//! NOT PORTED: lines 1 to 100, 108 to 144 and 150 to 206, which ask PowerShell for the table. What
//! they alone read (the process, the limits of time, the logger) is no parameter here.
//!
//! On every other platform the check of a process answers false before it asks anything (line 107).
//!
//! RECORDED DEVIATION: THE READER STARTS NOTHING AND WARNS NOTHING. The original's reader does not ask
//! for the platform: elsewhere it tries to start `powershell.exe` (line 174), which is not there,
//! warns once (line 191) and answers an empty list; from then on it answers the empty list at once
//! (line 150). The answer is the same here. Its three callers (processTreeSnapshotAsync.ts, lines 63,
//! 79 and 148) stand behind checks for win32 (lines 57, 77 and 131; read, not probed).
//!
//! The file has no type of its own.
//!
//! Proven by the `verify`, `read-first` and `read-again` rows of
//! lanes/t26/windows_process_list_probe.out (node 26.15.0; 24.14.0, which the original pins, is not
//! measured). Its row `control` is win32's answer.

use super::process_tree_types::ProcessIdentity;

/// Whether a process is still the one it was: never confirmed on a platform that is not win32.
pub fn verify_windows_process_identity_async() -> bool {
    false
}

/// The processes of a Windows system: none on a platform that is not win32.
pub fn read_windows_process_list_async() -> Vec<ProcessIdentity> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/windows_process_list_probe.out");

    fn rows(kinds: &[&str]) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| kinds.contains(&row["kind"].as_str().expect("a kind")))
            .collect()
    }

    #[test]
    fn no_process_is_confirmed_on_a_platform_that_is_not_win32() {
        let rows = rows(&["verify"]);
        assert_eq!(rows.len(), 10);
        let answer = json!(verify_windows_process_identity_async());
        let failed: Vec<&Value> = rows
            .iter()
            .filter(|row| row["answer"] != answer || row["calls"] != 0)
            .map(|row| &row["platform"])
            .collect();
        assert!(failed.is_empty(), "platforms {failed:?}");
    }

    #[test]
    fn the_table_is_empty_on_a_platform_that_is_not_win32() {
        let rows = rows(&["read-first", "read-again"]);
        assert_eq!(rows.len(), 3);
        let count = read_windows_process_list_async().len();
        let failed: Vec<&Value> = rows
            .iter()
            .filter(|row| row["answer"].as_array().map(Vec::len) != Some(count))
            .map(|row| &row["kind"])
            .collect();
        assert!(failed.is_empty(), "rows {failed:?}");
    }
}
