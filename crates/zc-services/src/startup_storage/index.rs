//! Port of `packages/services/src/startup-storage/index.ts` (37 lines): has the agent's own program
//! migrate the agent's database, and reads the report it prints.
//!
//! IT STARTS A PROGRAM, THE AGENT, WHICH MIGRATES A USER'S DATABASE. NOTHING CALLS THIS FILE YET,
//! AND THE PORT'S OWN COMMAND LINE DOES NOT ANSWER `storage-migrate` YET: whoever ports that side
//! owes it.
//!
//! The agent's arguments are cut in front of the first `app-server` or `agent-server`, and
//! `storage-migrate` takes their place. The file writes nothing itself, opens no connection, holds
//! no lock, and no id becomes a part of a path.
//!
//! The start stands behind [`MigrationRunner`]. [`ChildMigrationRunner`] is the real one, a
//! pass-through over `zc_rt::child::run_child_with`: ITS START IS READ, NOT TESTED, for no test and
//! no probe starts a program; the specification it hands on is tested.
//!
//! NO DEBUG: [`AgentProgram`] and [`StartupStorage`] hold arguments and an environment.
//!
//! RECORDED DEVIATIONS:
//! - The environment for an input without one is handed in when the struct is made. The original
//!   reads that of the process at every call.
//! - The errors are those of [`StorageMigrationError`]: no command line, no environment and no word
//!   of the child in their texts. The original hands on the error of `execFile`.
//! - WHAT THE CHILD WROTE TO ITS ERROR STREAM is kept in a member of the error, its last 4 KiB, cut
//!   between two characters. `run_child_with` keeps the FIRST 256 KiB of a stream: where the child
//!   wrote more, the kept part ends at that mark and not at the end of the stream.
//! - TOO MUCH OUTPUT DOES NOT END THE CHILD. Beyond 256 KiB on either stream node ends it (not
//!   probed), which would end a migration in its middle; here the rest is dropped, the child
//!   finishes, and the answer is an error all the same, as in the original. Its text says that the
//!   migration may have gone through.
//! - AN EXIT CODE OTHER THAN 0, OR AN END BY A SIGNAL, IS JUDGED BEFORE TOO MUCH OUTPUT. This order
//!   is the port's own, no row decides it: a migration that ended badly did not go through, and the
//!   text for too much output would say that it may have.
//! - A FIRED TOKEN: the original has none. The child's group gets the signal that asks it to end,
//!   and [`END_GRACE`] later the one that kills it: a migration that is asked to end may close its
//!   transaction. WHAT A KILL IN ITS MIDDLE LEAVES IN THE DATABASE IS NOT PROBED BY ANYONE. A child
//!   that ends well with a good report all the same is a migration that went through, and the report
//!   is the answer; every other end behind a fired token is `Cancelled`.
//! - Half of a surrogate pair in a report reads U+FFFD, where the original keeps the half.
//! - A variable that the command takes away with `undefined` cannot be said by the map of the
//!   contract: the base's value stays.
//!
//! As in the original there is NO LIMIT OF TIME: the token is the only end.
//! A `cwd` that is empty is handed to the runner as it is, and the real one takes it as none (what
//! node does with it is not probed). `windowsHide` has no counterpart here.
//!
//! Proven by the 78 rows of lanes/t26/startup_storage_probe.out behind its `meta` row (node 26.15.0;
//! 24.14.0, which the original pins, is not measured), taken with a double in the place of
//! `execFile`. jq refuses one of them, `half-a-pair`; the port's own reader takes it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use zc_rt::child::{ChildOutput, ChildSpec, KillPolicy, run_child_with};
use zc_rt::{CancelToken, Clock, RtError, RtResult};
use zc_shared::sqlite_migrations::contract::{
    MigrationResult, STORAGE_MIGRATION_COMMAND, storage_migration_report_schema,
};

pub use super::contract::{AgentStorageMigrationInput, StartupStorageContract};
use super::contract::{StorageMigrationError, StorageMigrationFailure};

/// How much of each stream of the child is kept.
const MAX_COMMAND_OUTPUT_BYTES: usize = 256 * 1024;

/// How much of the child's error stream an error keeps.
const KEPT_ERROR_STREAM_BYTES: usize = 4 * 1024;

/// The time between the signal that asks the child to end and the one that kills it. The child
/// changes a user's database: it gets time to close its transaction.
pub const END_GRACE: Duration = Duration::from_secs(5);

/// The program as it is started. Its environment is whole: nothing is inherited beside it.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentProgram {
    /// The program.
    pub program: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// Where it runs.
    pub cwd: Option<String>,
    /// Its environment.
    pub env: BTreeMap<String, String>,
}

/// Runs the agent's program to its end.
pub trait MigrationRunner: Send + Sync {
    /// Answers what the program wrote and how it ended. Where `cancel` fires midway the answer is
    /// `Ok` with what there is, and the caller asks its own token.
    fn run(&self, program: &AgentProgram, cancel: &CancelToken) -> RtResult<ChildOutput>;
}

/// The real runner.
pub struct ChildMigrationRunner {
    clock: Arc<dyn Clock>,
}

impl ChildMigrationRunner {
    /// A runner; the clock serves the child's supervision, no limit of time is set.
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        ChildMigrationRunner { clock }
    }
}

impl MigrationRunner for ChildMigrationRunner {
    fn run(&self, program: &AgentProgram, cancel: &CancelToken) -> RtResult<ChildOutput> {
        let policy = KillPolicy {
            term_to_kill: END_GRACE,
            ..KillPolicy::default()
        };
        run_child_with(&child_spec(program), cancel, None, &*self.clock, &policy)
    }
}

/// How the child is started: an argument list, its own environment alone, no input, a group of its
/// own.
fn child_spec(program: &AgentProgram) -> ChildSpec {
    let mut spec = ChildSpec::new(program.program.as_str())
        .args(program.args.iter().cloned())
        .clear_env()
        .max_output(MAX_COMMAND_OUTPUT_BYTES);
    for (name, value) in &program.env {
        spec = spec.env(name.as_str(), value.as_str());
    }
    match program.cwd.as_deref() {
        None | Some("") => spec,
        Some(directory) => spec.cwd(directory),
    }
}

/// Migrates the agent's database through the agent's own program.
pub struct StartupStorage {
    base_env: BTreeMap<String, String>,
    runner: Arc<dyn MigrationRunner>,
}

impl StartupStorage {
    /// `base_env` is the environment for an input that brings none.
    pub fn new(base_env: BTreeMap<String, String>, runner: Arc<dyn MigrationRunner>) -> Self {
        StartupStorage { base_env, runner }
    }
}

impl StartupStorageContract for StartupStorage {
    fn migrate_agent(
        &self,
        input: &AgentStorageMigrationInput,
        cancel: &CancelToken,
    ) -> Result<MigrationResult, StorageMigrationError> {
        let Some(program) = self.program_for(input) else {
            let failure = StorageMigrationFailure::UnresolvedCommand;
            return Err(StorageMigrationError::new(failure, String::new()));
        };
        let (failure, kept) = match self.runner.run(&program, cancel) {
            Ok(output) => match judge(&output) {
                Ok(result) => return Ok(result),
                Err(failure) => (failure, kept_end(&output)),
            },
            Err(RtError::Cancelled(reason)) => {
                (StorageMigrationFailure::Cancelled(reason), String::new())
            }
            Err(RtError::Io(error)) => {
                let kind = Some(error.kind());
                (StorageMigrationFailure::NotStarted(kind), String::new())
            }
            Err(_) => (StorageMigrationFailure::NotStarted(None), String::new()),
        };
        // No good report came: behind a fired token that is the caller's own stop.
        let failure = cancel
            .reason()
            .map_or(failure, StorageMigrationFailure::Cancelled);
        Err(StorageMigrationError::new(failure, kept))
    }
}

impl StartupStorage {
    /// The program that migrates: the agent's own, with the command in the place of its
    /// subcommand; none where the arguments name no subcommand.
    fn program_for(&self, input: &AgentStorageMigrationInput) -> Option<AgentProgram> {
        let command = &input.command;
        let args = command.args.as_deref().unwrap_or_default();
        let subcommand = args
            .iter()
            .position(|arg| arg == "app-server" || arg == "agent-server")?;
        let mut args = args[..subcommand].to_vec();
        args.push(STORAGE_MIGRATION_COMMAND.to_owned());
        let mut env = input.env.as_ref().unwrap_or(&self.base_env).clone();
        env.extend(command.env.clone().unwrap_or_default());
        Some(AgentProgram {
            program: command.command.clone(),
            args,
            cwd: command.cwd.clone(),
            env,
        })
    }
}

/// The report of a child that ended well, or the step at which it failed.
fn judge(output: &ChildOutput) -> Result<MigrationResult, StorageMigrationFailure> {
    if output.status != Some(0) {
        return Err(StorageMigrationFailure::Ended {
            code: output.status,
            signal: output.signal,
        });
    }
    if output.truncated {
        return Err(StorageMigrationFailure::TooMuchOutput);
    }
    read_report(&output.stdout_lossy()).ok_or(StorageMigrationFailure::InvalidReport)
}

/// The report without its `version` and its `kind`. Why a text is none is not said: the reason
/// could quote the text.
fn read_report(stdout: &str) -> Option<MigrationResult> {
    let value = zc_json::js_parse::js_json_parse(stdout).ok()?;
    let report = storage_migration_report_schema().parse(&value).ok()?;
    zc_schema::typed::from_value(report).ok()
}

/// The last [`KEPT_ERROR_STREAM_BYTES`] of the child's error stream, cut between two characters.
fn kept_end(output: &ChildOutput) -> String {
    let text = output.stderr_lossy();
    let mut start = text.len().saturating_sub(KEPT_ERROR_STREAM_BYTES);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_owned()
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::Path;
    use std::sync::Mutex;

    use serde_json::Value;
    use zc_rt::CancelReason;

    use super::super::contract::AgentCommand;
    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/startup_storage_probe.out");
    const GOOD: &str =
        r#"{"version":1,"kind":"storage-migrated","applied":["0020"],"backupSkipped":false}"#;
    /// The one row whose variable the port's map cannot take away.
    const NOT_PLAYABLE: &str = "command-takes-a-variable-away";
    /// The one row that jq refuses: its report holds half of a surrogate pair.
    const HALF_A_PAIR: &str = "half-a-pair";

    type Answer = RtResult<ChildOutput>;

    /// Stands in the place of the real runner: keeps every start, answers once, and fires the
    /// caller's token first where the case says so.
    struct Double {
        answer: Mutex<Option<Answer>>,
        fires: Option<CancelReason>,
        starts: Mutex<Vec<AgentProgram>>,
    }

    impl MigrationRunner for Double {
        fn run(&self, program: &AgentProgram, cancel: &CancelToken) -> Answer {
            self.starts.lock().expect("starts").push(program.clone());
            if let Some(reason) = &self.fires {
                cancel.cancel(reason.clone());
            }
            let answer = self.answer.lock().expect("answer").take();
            answer.expect("the program is started once")
        }
    }

    type Outcome = Result<MigrationResult, StorageMigrationError>;

    fn play(
        base_env: BTreeMap<String, String>,
        input: &AgentStorageMigrationInput,
        answer: Answer,
        fires: Option<CancelReason>,
    ) -> (Outcome, Vec<AgentProgram>) {
        let double = Arc::new(Double {
            answer: Mutex::new(Some(answer)),
            fires,
            starts: Mutex::new(Vec::new()),
        });
        let storage = StartupStorage::new(base_env, double.clone());
        let outcome = storage.migrate_agent(input, &CancelToken::new());
        let starts = double.starts.lock().expect("starts").clone();
        (outcome, starts)
    }

    fn rows() -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| zc_json::js_parse::js_json_parse(line).expect("a row is JSON"))
            .collect()
    }

    fn name_of(row: &Value) -> &str {
        row["name"].as_str().unwrap_or("meta")
    }

    /// A text of a row; a member that is missing or `undefined` is none.
    fn text(value: &Value) -> Option<String> {
        value
            .as_str()
            .filter(|text| *text != "@UNDEFINED@")
            .map(str::to_owned)
    }

    fn texts(value: &Value) -> Option<Vec<String>> {
        value
            .as_array()
            .map(|list| list.iter().filter_map(text).collect())
    }

    fn variables(value: &Value) -> Option<BTreeMap<String, String>> {
        value.as_object().map(|members| {
            members
                .iter()
                .filter_map(|(name, value)| Some((name.clone(), text(value)?)))
                .collect()
        })
    }

    fn input_of(row: &Value) -> AgentStorageMigrationInput {
        let command = &row["input"]["command"];
        AgentStorageMigrationInput {
            command: AgentCommand {
                command: text(&command["command"]).expect("a program"),
                args: texts(&command["args"]),
                cwd: text(&command["cwd"]),
                env: variables(&command["env"]),
            },
            env: variables(&row["input"]["env"]),
        }
    }

    fn starts_of(row: &Value) -> Vec<AgentProgram> {
        let calls = row["calls"].as_array().expect("calls");
        calls
            .iter()
            .map(|call| AgentProgram {
                program: text(&call["program"]).expect("a program"),
                args: texts(&call["args"]).expect("arguments"),
                cwd: text(&call["options"]["cwd"]),
                env: variables(&call["options"]["env"]).expect("an environment"),
            })
            .collect()
    }

    fn output(status: Option<i32>, stdout: &str, stderr: &str) -> ChildOutput {
        ChildOutput {
            status,
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
            ..ChildOutput::default()
        }
    }

    /// What `zc_rt` answers for the child of a row, and the port's failure where the child failed.
    fn child_of(row: &Value) -> (Answer, Option<StorageMigrationFailure>) {
        let child = &row["child"];
        let stdout = text(&child["stdout"]).unwrap_or_default();
        let stderr = text(&child["stderr"]).unwrap_or_default();
        let error = &child["error"];
        if error.is_null() {
            return (Ok(output(Some(0), &stdout, &stderr)), None);
        }
        let ended = |code, signal| StorageMigrationFailure::Ended { code, signal };
        let not_started = |number: i32, kind| {
            let answer = Err(RtError::Io(io::Error::from_raw_os_error(number)));
            (
                answer,
                Some(StorageMigrationFailure::NotStarted(Some(kind))),
            )
        };
        if let Some(code) = error["code"].as_i64() {
            let code = i32::try_from(code).ok();
            return (Ok(output(code, &stdout, &stderr)), Some(ended(code, None)));
        }
        match (error["code"].as_str(), error["signal"].as_str()) {
            (Some("ENOENT"), _) => not_started(2, io::ErrorKind::NotFound),
            (Some("EACCES"), _) => not_started(13, io::ErrorKind::PermissionDenied),
            (Some("ERR_CHILD_PROCESS_STDIO_MAXBUFFER"), _) => {
                let mut long = output(Some(0), &stdout, &stderr);
                long.truncated = true;
                (Ok(long), Some(StorageMigrationFailure::TooMuchOutput))
            }
            (None, Some("SIGKILL")) => {
                let mut killed = output(None, &stdout, &stderr);
                killed.signal = Some(9);
                (Ok(killed), Some(ended(None, Some(9))))
            }
            _ => panic!("a child of an unknown kind: {}", name_of(row)),
        }
    }

    fn process_env(rows: &[Value]) -> BTreeMap<String, String> {
        variables(&rows[0]["processEnv"]).expect("the environment of the meta row")
    }

    /// The start and the answer of every row but the one that the map cannot say.
    #[test]
    fn every_row_starts_and_answers_as_the_original() {
        let rows = rows();
        let base = process_env(&rows);
        let mut failures = Vec::new();
        let mut played = 0;
        for row in rows[1..].iter().filter(|row| name_of(row) != NOT_PLAYABLE) {
            played += 1;
            let mut fail = |what: &str| failures.push(format!("{}: {what}", name_of(row)));
            let (answer, failure) = child_of(row);
            let (outcome, starts) = play(base.clone(), &input_of(row), answer, None);
            if starts != starts_of(row) {
                fail("another start");
            }
            let expected = &row["outcome"];
            match outcome {
                Ok(result) => {
                    let value = serde_json::to_value(result).expect("a result is JSON");
                    if value != expected["result"] {
                        fail("another result");
                    }
                    let same_text =
                        Some(zc_json::stringify::to_string(&value)) == text(&expected["text"]);
                    if !same_text && name_of(row) != HALF_A_PAIR {
                        fail("another text of the result");
                    }
                }
                Err(_) if expected["ok"] == true => fail("an error"),
                Err(error) => match failure {
                    Some(failure) if *error.failure() != failure => fail("another failure"),
                    None if Some(error.to_string()) != text(&expected["message"]) => {
                        fail("another message");
                    }
                    _ => {}
                },
            }
        }
        assert_eq!(played, 77);
        assert!(failures.is_empty(), "{} {failures:#?}", failures.len());
    }

    /// The original takes the base's variable away; the port's map cannot say it.
    #[test]
    fn a_variable_that_the_command_takes_away_stays() {
        let rows = rows();
        let row = rows
            .iter()
            .find(|row| name_of(row) == NOT_PLAYABLE)
            .expect("the row");
        assert!(!starts_of(row)[0].env.contains_key("SHARED"));
        let (answer, _) = child_of(row);
        let (_, starts) = play(process_env(&rows), &input_of(row), answer, None);
        assert!(starts[0].env.get("SHARED").is_some_and(|it| it == "base"));
    }

    fn plain_input() -> AgentStorageMigrationInput {
        AgentStorageMigrationInput {
            command: AgentCommand {
                command: "/opt/agent/run".to_owned(),
                args: Some(vec!["app-server".to_owned()]),
                cwd: None,
                env: None,
            },
            env: None,
        }
    }

    #[test]
    fn a_good_report_behind_a_fired_token_is_the_answer() {
        let answer = Ok(output(Some(0), GOOD, ""));
        let fires = Some(CancelReason::User);
        let (outcome, _) = play(BTreeMap::new(), &plain_input(), answer, fires);
        assert!(outcome.is_ok_and(|result| result.applied == ["0020"]));
    }

    #[test]
    fn every_other_end_behind_a_fired_token_is_cancelled() {
        let mut long = output(Some(0), GOOD, "");
        long.truncated = true;
        let mut ended = output(None, "", "MARKED");
        ended.signal = Some(15);
        let cases: [(&str, Answer); 6] = [
            ("ended by the signal", Ok(ended)),
            (
                "another code with a good report",
                Ok(output(Some(1), GOOD, "")),
            ),
            ("no report", Ok(output(Some(0), "", ""))),
            ("too much output", Ok(long)),
            (
                "not started",
                Err(RtError::Io(io::Error::from_raw_os_error(2))),
            ),
            (
                "fired before the start",
                Err(RtError::Cancelled(CancelReason::User)),
            ),
        ];
        let mut failures = Vec::new();
        for (name, answer) in cases {
            let fires = Some(CancelReason::User);
            let (outcome, _) = play(BTreeMap::new(), &plain_input(), answer, fires);
            let cancelled = StorageMigrationFailure::Cancelled(CancelReason::User);
            if !outcome.is_err_and(|error| *error.failure() == cancelled) {
                failures.push(name);
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }

    /// Whole where it is short, else its last 4 KiB, cut between two characters, with every way the
    /// child itself can fail; and in neither text of the error.
    #[test]
    fn the_end_of_the_error_stream_is_kept() {
        // Two bytes a character and one at the end: 4096 from the end lies inside a character.
        let long = format!("{}x", "\u{e9}".repeat(3000));
        let mut failures = Vec::new();
        for (name, status, truncated, stdout) in [
            ("another code", Some(1), false, GOOD),
            ("no report", Some(0), false, ""),
            ("too much output", Some(0), true, GOOD),
        ] {
            for (size, stderr) in [("short", "MARKED"), ("long", long.as_str())] {
                let mut answer = output(status, stdout, stderr);
                answer.truncated = truncated;
                let (outcome, _) = play(BTreeMap::new(), &plain_input(), Ok(answer), None);
                let Err(error) = outcome else {
                    failures.push(format!("{name}, {size}: no error"));
                    continue;
                };
                let kept = error.kept_error_stream();
                let right = match size {
                    "short" => kept == stderr,
                    _ => kept.len() == 4095 && stderr.ends_with(kept),
                };
                if !right {
                    failures.push(format!("{name}, {size}: another end is kept"));
                }
                if format!("{error} {error:?}").contains("MARKED") {
                    failures.push(format!("{name}, {size}: a text holds the stream"));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// Builds the specification and starts nothing.
    #[test]
    fn the_real_runner_hands_on_the_program_whole() {
        let mut program = AgentProgram {
            program: "/opt/agent/run".to_owned(),
            args: vec!["two words".to_owned(), "storage-migrate".to_owned()],
            cwd: Some("/work/agent".to_owned()),
            env: BTreeMap::from([("NAME".to_owned(), "value".to_owned())]),
        };
        let spec = child_spec(&program);
        assert!(spec.program == program.program && spec.args == program.args);
        assert!(spec.clear_env && spec.env == [("NAME".to_owned(), "value".to_owned())]);
        assert_eq!(spec.cwd.as_deref(), Some(Path::new("/work/agent")));
        assert!(spec.new_process_group && spec.stdin.is_none());
        let rows = rows();
        let limit = &rows[1]["calls"][0]["options"]["maxBuffer"];
        assert_eq!(limit.as_u64(), u64::try_from(spec.max_output_bytes).ok());
        for none in [None, Some(String::new())] {
            program.cwd = none;
            assert_eq!(child_spec(&program).cwd, None);
        }
    }
}
