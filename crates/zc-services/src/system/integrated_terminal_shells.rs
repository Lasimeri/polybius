//! Port of `packages/services/src/system/integratedTerminalShells.ts` (125 lines), but for its
//! win32 branches: the shells that a user can choose for the integrated terminal.
//!
//! NOT PORTED: lines 21 to 125, which run on win32 alone: the command prompt of `ComSpec`, and Git
//! Bash at its two usual places or beside the `git` of `PATH` and `PATHEXT`. On every other
//! platform the original answers an empty list (line 17) and asks neither its environment nor its
//! check of a path. Those three inputs serve the win32 lines only and are no parameters here.
//!
//! The file has no type of its own.
//!
//! Proven by the 10 `platform` rows of lanes/t26/terminal_shells_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). Its row `control` is win32's answer.

use zc_shared::protocol::IntegratedTerminalShellOption;

/// The shells that can be chosen: none on a platform that is not win32.
pub fn list_integrated_terminal_shell_options() -> Vec<IntegratedTerminalShellOption> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/terminal_shells_probe.out");

    #[test]
    fn every_platform_but_win32_has_no_shell_to_choose() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == "platform")
            .collect();
        assert_eq!(rows.len(), 10);
        let answer = json!(list_integrated_terminal_shell_options());
        let failed: Vec<&Value> = rows
            .iter()
            .filter(|row| row["answer"] != answer || row["calls"] != 0)
            .map(|row| &row["platform"])
            .collect();
        assert!(failed.is_empty(), "platforms {failed:?}");
    }
}
