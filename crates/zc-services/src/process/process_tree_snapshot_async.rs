//! Port of `packages/services/src/process/processTreeSnapshotAsync.ts` (159 lines), but for its win32
//! half: which processes belong to a child, asked under the names that the file's callers use.
//!
//! OFF WIN32 THE FILE ASKS THE SYSTEM FOR NOTHING ITSELF: each of its functions hands on to its twin
//! in process_tree_snapshot.rs (lines 58, 77 and 132). Which program is asked, its limits of time
//! and of output, the caller's token and the warnings are that file's, and its header names them.
//!
//! NOT PORTED, the lines for win32, where this program does not run: 16 to 51, 60 to 70, 78 to 125
//! and 134 to 158 (the PowerShell list, the walk over it, the creation times of Windows).
//!
//! THE NAMES SAY "async" AND EACH FUNCTION THAT ASKS BLOCKS ITS CALLER, for up to the program's limit
//! and the grace of its kill. The original blocks there too: its program has run before its promise
//! is there (the rows' member `programsBeforeTheWait`).
//!
//! NO CALLER LOGS OR SAVES A `start_time`: ON DARWIN IT HOLDS THE PROCESS'S COMMAND LINE, OF ANOTHER
//! USER'S PROCESS TOO, AND A COMMAND LINE CAN HOLD A KEY. The debug text of an identity does not show
//! it (process_tree_types.rs); this file cannot enforce the rest.
//!
//! The file has no type, no lock, no thread and no text of its own.
//!
//! Proven by the 16 cases of lanes/t26/process_tree_snapshot_async_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured), taken over doubles: no program was started and no
//! process of a machine was read.

use zc_rt::CancelToken;
use zc_shared::errors::SharedError;

use super::process_tree_snapshot::{
    ProcessTreeSources, capture_exited_root_descendants_snapshot, capture_process_tree_snapshot,
    filter_current_process_identities,
};
use super::process_tree_types::{
    ProcessIdentity, ProcessTreeSnapshot, ProcessTreeTerminatorOptions,
};

pub use super::windows_process_list_async::verify_windows_process_identity_async;

/// Which of these processes still run as the same processes. Blocks its caller.
pub fn filter_current_process_identities_async(
    identities: &[ProcessIdentity],
    sources: &ProcessTreeSources,
    options: &ProcessTreeTerminatorOptions,
    cancel: &CancelToken,
) -> Result<Vec<ProcessIdentity>, SharedError> {
    filter_current_process_identities(identities, sources, options, cancel)
}

/// The child and everything that belongs to it; none when the child has no process id or is not
/// found. Blocks its caller.
pub fn capture_process_tree_snapshot_async(
    child_pid: Option<u32>,
    sources: &ProcessTreeSources,
    options: &ProcessTreeTerminatorOptions,
    cancel: &CancelToken,
) -> Result<Option<ProcessTreeSnapshot>, SharedError> {
    capture_process_tree_snapshot(child_pid, sources, options, cancel)
}

/// What a root that has ended left behind: always none off win32, and nothing is asked.
pub fn capture_exited_root_descendants_snapshot_async() -> Option<ProcessTreeSnapshot> {
    capture_exited_root_descendants_snapshot()
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_rt::CancelReason;

    use super::super::process_tree_snapshot::{
        ProcessStatReader, ProcessTableLimits, ProcessTableProgram, ProcessTableRun,
        ProcessTreePlatform,
    };
    use super::super::process_tree_types::ProcessTreeTerminatorLogger;
    use super::*;

    const RECORD: &str =
        include_str!("../../../../lanes/t26/process_tree_snapshot_async_probe.out");

    fn number(value: &Value) -> u32 {
        let number = value.as_u64().expect("a whole number");
        u32::try_from(number).expect("a process id")
    }

    fn text(value: &Value) -> String {
        value.as_str().expect("a text").to_string()
    }

    fn list(value: &Value) -> &[Value] {
        value.as_array().expect("a list")
    }

    fn identities_of(value: &Value) -> Vec<ProcessIdentity> {
        let identity = |value: &Value| ProcessIdentity {
            parent_pid: number(&value["parentPid"]),
            pid: number(&value["pid"]),
            process_group_id: value.get("processGroupId").map(number),
            start_time: text(&value["startTime"]),
        };
        list(value).iter().map(identity).collect()
    }

    fn snapshot_of(value: &Value) -> Option<ProcessTreeSnapshot> {
        (!value.is_null()).then(|| ProcessTreeSnapshot {
            root_pid: number(&value["rootPid"]),
            descendant_pids: list(&value["descendantPids"]).iter().map(number).collect(),
            identities: identities_of(&value["identities"]),
            identity_verification: None,
        })
    }

    /// The whole system in the place of `ps`, `/proc` and the logger, with every call.
    struct System {
        status: i32,
        table: String,
        stats: Value,
        programs: Mutex<Vec<Value>>,
        reads: Mutex<Vec<Value>>,
        warnings: Mutex<Vec<Value>>,
    }

    impl ProcessTableProgram for System {
        fn run(
            &self,
            args: &[&str],
            _limits: &ProcessTableLimits,
            _cancel: &CancelToken,
        ) -> Result<ProcessTableRun, SharedError> {
            let mut programs = self.programs.lock().expect("no test panics here");
            programs.push(json!({ "program": "ps", "args": args }));
            Ok(ProcessTableRun {
                error_code: None,
                signal: None,
                status: Some(self.status),
                stdout: self.table.clone(),
            })
        }
    }

    impl ProcessStatReader for System {
        fn read(&self, pid: u32) -> io::Result<Vec<u8>> {
            let mut reads = self.reads.lock().expect("no test panics here");
            reads.push(json!(format!("/proc/{pid}/stat")));
            let found = self.stats[pid.to_string()].as_str();
            found
                .map(|text| text.as_bytes().to_vec())
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }
    }

    impl ProcessTreeTerminatorLogger for System {
        fn warn(&self, trace_id: Option<&str>, args: &[&str]) {
            let mut warnings = self.warnings.lock().expect("no test panics here");
            warnings.push(json!({ "traceId": trace_id, "args": args }));
        }
    }

    fn system(run: &Value, stats: &Value) -> Arc<System> {
        Arc::new(System {
            status: run["status"].as_i64().map_or(0, |status| status as i32),
            table: text(&run["stdout"]),
            stats: stats.clone(),
            programs: Mutex::default(),
            reads: Mutex::default(),
            warnings: Mutex::default(),
        })
    }

    fn handed_in(
        system: &Arc<System>,
        platform: ProcessTreePlatform,
    ) -> (ProcessTreeSources, ProcessTreeTerminatorOptions) {
        let sources = ProcessTreeSources {
            platform,
            table: system.clone(),
            stat: system.clone(),
        };
        let options = ProcessTreeTerminatorOptions {
            trace_id: Some("trace-1".to_string()),
            log: Some(system.clone()),
            ..ProcessTreeTerminatorOptions::default()
        };
        (sources, options)
    }

    fn calls(calls: &Mutex<Vec<Value>>) -> Value {
        json!(*calls.lock().expect("no test panics here"))
    }

    #[test]
    fn every_case_answers_asks_and_warns_as_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] != "meta")
            .collect();
        assert_eq!(rows.len(), 16);
        let mut failed = Vec::new();
        for row in &rows {
            let platform = match row["platform"].as_str() {
                Some("darwin") => ProcessTreePlatform::Darwin,
                _ => ProcessTreePlatform::Linux,
            };
            let system = system(&row["run"], &row["stats"]);
            let (sources, options) = handed_in(&system, platform);
            let token = CancelToken::new();
            let input = &row["input"];
            let answers_as_the_original = match row["kind"].as_str() {
                Some("filter") => {
                    let asked = identities_of(&input["identities"]);
                    filter_current_process_identities_async(&asked, &sources, &options, &token)
                        .is_ok_and(|answer| answer == identities_of(&row["answer"]))
                }
                Some("capture") => {
                    let child = (!input["child"].is_null()).then(|| number(&input["child"]));
                    capture_process_tree_snapshot_async(child, &sources, &options, &token)
                        .is_ok_and(|answer| answer == snapshot_of(&row["answer"]))
                }
                _ => {
                    capture_exited_root_descendants_snapshot_async() == snapshot_of(&row["answer"])
                }
            };
            for (part, holds) in [
                ("answer", answers_as_the_original),
                ("programs", calls(&system.programs) == row["programs"]),
                ("reads", calls(&system.reads) == row["reads"]),
                ("warnings", calls(&system.warnings) == row["warnings"]),
            ] {
                if !holds {
                    let name = format!("{}/{}/{}", row["kind"], row["name"], row["platform"]);
                    failed.push(format!("{name}: {part}"));
                }
            }
        }
        assert!(failed.is_empty(), "{} parts: {failed:#?}", failed.len());
    }

    #[test]
    fn a_command_line_stands_in_no_debug_text_error_or_warning() {
        const WORD: &str = "marked-word-of-a-command-line";
        let when = "Mon Jan 5 09:00:00 2026";
        let table = format!("50 1 50 {when} /invented/bin/tool {WORD}\n");
        let known = [ProcessIdentity {
            parent_pid: 1,
            pid: 50,
            process_group_id: Some(50),
            start_time: format!("{when}|command:/invented/bin/tool {WORD}"),
        }];
        let mut carried = Vec::new();
        let mut shown = Vec::new();
        for (case, status, fires) in [
            ("found", 0, false),
            ("failed", 1, false),
            ("fired", 0, true),
        ] {
            let system = system(&json!({ "status": status, "stdout": table }), &Value::Null);
            let (sources, options) = handed_in(&system, ProcessTreePlatform::Darwin);
            let token = CancelToken::new();
            if fires {
                token.cancel(CancelReason::User);
            }
            let filtered =
                filter_current_process_identities_async(&known, &sources, &options, &token);
            let captured =
                capture_process_tree_snapshot_async(Some(50), &sources, &options, &token);
            if filtered.as_ref().is_ok_and(|answer| answer == &known) {
                carried.push(("filter", case));
            }
            if matches!(&captured, Ok(Some(snapshot)) if snapshot.identities == known) {
                carried.push(("capture", case));
            }
            let messages = [filtered.as_ref().err(), captured.as_ref().err()]
                .map(|error| error.map(ToString::to_string).unwrap_or_default());
            for (part, text) in [
                ("filter", format!("{filtered:?}")),
                ("capture", format!("{captured:?}")),
                ("errors", messages.concat()),
                ("warnings", calls(&system.warnings).to_string()),
            ] {
                if text.contains(WORD) {
                    shown.push((part, case));
                }
            }
        }
        assert!(shown.is_empty(), "the word is shown by {shown:?}");
        // The word did go through both functions.
        assert_eq!(carried, [("filter", "found"), ("capture", "found")]);
    }

    #[test]
    fn a_fired_token_of_the_caller_asks_nothing() {
        let cancelled = format!("{:?}", SharedError::from(CancelReason::User));
        let table = "50 1 50 Mon Jan 5 09:00:00 2026\n";
        let known = [ProcessIdentity {
            parent_pid: 1,
            pid: 50,
            process_group_id: Some(50),
            start_time: "Mon Jan 5 09:00:00 2026|command:".to_string(),
        }];
        let mut failed = Vec::new();
        for name in ["filter", "capture"] {
            let system = system(&json!({ "stdout": table }), &Value::Null);
            let (sources, options) = handed_in(&system, ProcessTreePlatform::Darwin);
            let token = CancelToken::new();
            token.cancel(CancelReason::User);
            let error = if name == "filter" {
                filter_current_process_identities_async(&known, &sources, &options, &token).err()
            } else {
                capture_process_tree_snapshot_async(Some(50), &sources, &options, &token).err()
            };
            let is_cancelled = error.is_some_and(|error| format!("{error:?}") == cancelled);
            if !is_cancelled || calls(&system.programs) != json!([]) {
                failed.push(name);
            }
        }
        assert!(failed.is_empty(), "{failed:?}");
    }
}
