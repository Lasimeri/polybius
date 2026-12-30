//! Port of packages/services/src/git/providers/gitCommandProvider.ts: runs one command of the
//! version control program, with a limit of time and a limit of output.
//!
//! THIS FILE STARTS A PROGRAM.
//!
//! WHAT EVERY CALLER MUST KNOW
//! - THIS FILE CHECKS NO ARGUMENT, as the original checks none. A CALLER GUARDS EVERY TEXT THAT CAN
//!   BECOME AN OPTION OR A PATHSPEC.
//! - A CALLER WHOSE COMMAND CHANGES A REPOSITORY SETS `let_child_finish`. Without it a child that
//!   writes more than the limit of output is ended in the middle of its work, as in the original.
//!
//! NO DEBUG stands on the options, the start and the result: they hold arguments, an environment, a
//! directory and what the program wrote. No error, log line or panic text of the file quotes one of
//! them. A failed start names the program and the system's code, nothing else of the runner's error.
//!
//! HOW IT WAITS. `run` works on its caller's thread and waits in one place, `GitCommandChild::next`.
//! The file has no thread and no lock. The limit of time and both graces run on the clock that is
//! handed in; each is a token with a deadline that wakes the wait. What ends each wait:
//! - running: the exit, the limit of time, the caller's token, a piece that crosses the limit of
//!   output (not with `let_child_finish`);
//! - behind SIGTERM: the exit, or the first grace, then SIGKILL;
//! - behind SIGKILL: the exit, or the second grace; then the child is given up.
//!
//! What began the ending stays the reason; a limit or a token that comes later changes nothing.
//!
//! RECORDED DEVIATIONS
//! 1. The runner (crates/zc-rt/src/child.rs) signals the whole tree, and the child has a session of
//!    its own; the original signals one child.
//! 2. Behind too much output SIGKILL comes after the first grace, and a child that outlives it is
//!    given up after the second, not marked as timed out. The original waits for the limit of time.
//! 3. SIGTERM is sent once. The original sends a second one at the limit of time behind too much
//!    output, and at too much output behind the limit of time.
//! 4. `run` takes a token. It ends the child by the same steps and the answer is `Cancelled`. An
//!    exit that is there wins; where the token and the limit of time are seen at one look, the token
//!    wins (no row decides that).
//! 5. This file sends no signal to a tree whose leader has exited. Its exit event can still be
//!    missing, because the runner first waits for a pipe that is held; the runner reports such an
//!    exit within one second, which lies inside the first grace. The exit is awaited for that grace
//!    alone: behind a token it wins, behind the limit of time the answer stays timed out. Behind the
//!    grace the child is given up, AND THEN THE RUNNER'S DROP SENDS SIGKILL TO ITS PROCESS GROUP, the
//!    leader exited or not: a descendant that holds a pipe is ended there. It is reached only where
//!    the exit event stays out for a whole grace (read, not tested).
//! 6. Each stream is decoded once, at its end. The original decodes piece by piece and damages a
//!    letter that lies over two pieces.
//! 7. A start that fails is an answer with the code -2 in every case; the original rejects where the
//!    start itself throws. Without a code of the system the text is the port's own.
//! 8. A descendant that holds a pipe behind a clean exit is left alive, and what it writes later is
//!    lost (the runner's way), except where the child is given up without a reported end: there the
//!    drop of deviation 5 ends it (read, not tested).
//! 9. The events can end without an exit: no code, no signal, and the child is marked as given up
//!    where its leader has not exited.
//!
//! LETTING GO OF A CHILD IS DROPPING IT, and the runner's drop sends SIGKILL to the process group of
//! a child whose end it has not reported, the leader exited or not (child.rs 486 to 498 and 1339 to
//! 1347).
//!
//! THE RUNNER'S INVENTED EXIT. Where the runner gives a child up it reports "ended by SIGKILL"
//! (child.rs 1226 to 1229). It is never taken for a real exit here: the runner's own two limits are
//! `RUNNER_BACKSTOP`, so its giving up lies at least that long behind SIGKILL, and this file has
//! given the child up before. WHOEVER HANDS IN LONGER GRACES HANDS IN A STARTER WITH LONGER LIMITS.
//!
//! NOT TESTED, FOR NO TEST STARTS A PROGRAM: THE START ITSELF, THE CLOSED INPUT, THE SIGNALS TO A
//! REAL TREE, A DESCENDANT THAT HOLDS A PIPE, THE KILL AT THE DROP, THE CODES OF REAL FAILED STARTS.
//!
//! NOT PORTED: the branch of win32 (lines 50 to 64) and `platform`, which serves it alone.
//!
//! Rows: lanes/t26/command_provider_probe.out (node 26.15.0; 24.14.0, which the original pins, is
//! not measured).

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use zc_libs::fsx::io_error_code;
use zc_rt::child::{ChildEvent, ChildSpec, KillPolicy, RunningChild, spawn_child_with};
use zc_rt::error::{RtError, RtResult};
use zc_rt::{CancelToken, Clock, SystemClock, signal};

use super::git_environment_provider::{GitEnvironmentProvider, create_git_environment_provider};
use crate::git::config::{DEFAULT_GIT_COMMAND_TIMEOUT_MS, DEFAULT_GIT_OUTPUT_BYTES};

/// The time between SIGTERM and SIGKILL (line 39).
pub const DEFAULT_TIMEOUT_KILL_GRACE: Duration = Duration::from_millis(2_000);
/// The time between SIGKILL and giving the child up (line 40).
pub const DEFAULT_TIMEOUT_FORCE_KILL_GRACE: Duration = Duration::from_millis(2_000);
/// The runner's own two limits: a backstop behind this file's graces, see the header.
const RUNNER_BACKSTOP: Duration = Duration::from_millis(4_000);

/// One command. No Debug: it holds arguments and an environment.
#[derive(Clone, Default, PartialEq)]
pub struct GitCommandExecutionOptions {
    pub cwd: String,
    /// Handed on as they are. THE CALLER GUARDS THEM.
    pub args: Vec<String>,
    pub timeout_ms: Option<u64>,
    /// The limit of each stream, in bytes.
    pub max_output_bytes: Option<usize>,
    /// Laid over the provider's environment; a name without a value is taken out.
    pub env: Option<BTreeMap<String, Option<String>>>,
    /// The port's own: too much output does not end the child; the rest of both streams is dropped
    /// and the limit of time still holds. A COMMAND THAT CHANGES A REPOSITORY SETS IT.
    pub let_child_finish: bool,
}

/// How a command ended. No Debug: it holds arguments and output.
#[derive(Clone, PartialEq)]
pub struct GitCommandExecutionResult {
    pub binary_path: String,
    pub cwd: String,
    pub args: Vec<String>,
    pub stdout: String,
    pub stderr: String,
    /// -2 for a start that failed.
    pub exit_code: Option<i32>,
    /// The signal's name. The port's own: a number without a name is its decimal digits.
    pub signal: Option<String>,
    pub duration_ms: i64,
    pub timed_out: bool,
    pub timeout_ms: Option<u64>,
    pub timeout_elapsed_ms: Option<i64>,
    pub timeout_close_delay_ms: Option<i64>,
    pub force_kill_attempted: Option<bool>,
    /// The child was given up and may live.
    pub orphaned: Option<bool>,
    pub output_truncated: bool,
}

/// Finds the version control program and runs its commands. Both methods wait and take a token.
pub trait GitCommandProvider: Send + Sync {
    fn resolve_git_binary(&self, cancel: &CancelToken) -> RtResult<Option<String>>;
    fn run(
        &self,
        options: &GitCommandExecutionOptions,
        cancel: &CancelToken,
    ) -> RtResult<GitCommandExecutionResult>;
}

/// What is started. No Debug: it holds the whole environment.
pub struct GitCommandStart<'a> {
    pub program: &'a str,
    pub args: &'a [String],
    pub cwd: &'a str,
    pub env: BTreeMap<String, String>,
}

/// Starts a command without input.
pub trait GitCommandStarter: Send + Sync {
    fn start(&self, start: &GitCommandStart<'_>) -> RtResult<Box<dyn GitCommandChild>>;
}

/// A started command. Dropping it lets go of it.
pub trait GitCommandChild {
    /// Waits for a piece of a stream or for the exit, which comes behind the output. What is there
    /// is answered before `wake` is heeded; `Cancelled` once `wake` has fired; another error when
    /// nothing more can come.
    fn next(&self, wake: &CancelToken) -> RtResult<ChildEvent>;
    /// True once the child itself has exited, also while its exit event is still to come.
    fn has_exited(&self) -> bool;
    /// SIGTERM to the tree.
    fn terminate(&self);
    /// SIGKILL to the tree.
    fn kill(&self);
}

/// The real start: a pass-through to the runner. NOT TESTED.
pub struct SystemGitCommandStarter;

struct SystemGitCommandChild(RunningChild);

impl GitCommandStarter for SystemGitCommandStarter {
    fn start(&self, start: &GitCommandStart<'_>) -> RtResult<Box<dyn GitCommandChild>> {
        let mut spec = ChildSpec::new(start.program)
            .args(start.args.iter().cloned())
            .cwd(start.cwd)
            .clear_env()
            .process_group(true);
        for (name, value) in &start.env {
            spec = spec.env(name, value);
        }
        let policy = KillPolicy {
            term_to_kill: RUNNER_BACKSTOP,
            force_exit_after_kill: RUNNER_BACKSTOP,
            ..KillPolicy::default()
        };
        let mut child = spawn_child_with(&spec, &policy)?;
        child.close_stdin();
        Ok(Box::new(SystemGitCommandChild(child)))
    }
}

impl GitCommandChild for SystemGitCommandChild {
    fn next(&self, wake: &CancelToken) -> RtResult<ChildEvent> {
        self.0.events().recv(wake)
    }

    fn has_exited(&self) -> bool {
        self.0.try_wait().is_some()
    }

    fn terminate(&self) {
        self.0.kill_tree();
    }

    fn kill(&self) {
        self.0.kill_now();
    }
}

/// The provider over the real runner, the real clock and the default environment provider.
pub fn create_git_command_provider() -> Arc<dyn GitCommandProvider> {
    create_git_command_provider_with(
        create_git_environment_provider(),
        Arc::new(SystemGitCommandStarter),
        Arc::new(SystemClock::new()),
        DEFAULT_TIMEOUT_KILL_GRACE,
        DEFAULT_TIMEOUT_FORCE_KILL_GRACE,
    )
}

/// The provider over what is handed in.
pub fn create_git_command_provider_with(
    environment: Arc<dyn GitEnvironmentProvider>,
    starter: Arc<dyn GitCommandStarter>,
    clock: Arc<dyn Clock>,
    kill_grace: Duration,
    force_kill_grace: Duration,
) -> Arc<dyn GitCommandProvider> {
    Arc::new(CommandProvider {
        environment,
        starter,
        clock,
        kill_grace,
        force_kill_grace,
    })
}

struct CommandProvider {
    environment: Arc<dyn GitEnvironmentProvider>,
    starter: Arc<dyn GitCommandStarter>,
    clock: Arc<dyn Clock>,
    kill_grace: Duration,
    force_kill_grace: Duration,
}

impl GitCommandProvider for CommandProvider {
    fn resolve_git_binary(&self, cancel: &CancelToken) -> RtResult<Option<String>> {
        self.environment.resolve_git_binary(cancel)
    }

    fn run(
        &self,
        options: &GitCommandExecutionOptions,
        cancel: &CancelToken,
    ) -> RtResult<GitCommandExecutionResult> {
        let program = self
            .resolve_git_binary(cancel)?
            .filter(|program| !program.is_empty())
            .ok_or_else(|| RtError::Io(io::Error::other("Git binary is not available")))?;
        cancel.check()?;
        let mut env = self.environment.create_command_env();
        for (name, value) in options.env.iter().flatten() {
            match value {
                Some(value) => env.insert(name.clone(), value.clone()),
                None => env.remove(name),
            };
        }
        let mut running = Running {
            clock: self.clock.as_ref(),
            options,
            program: &program,
            timeout_ms: options.timeout_ms.unwrap_or(DEFAULT_GIT_COMMAND_TIMEOUT_MS),
            started_at: self.clock.wall_ms(),
            stdout: Vec::new(),
            stderr: Vec::new(),
            truncated: false,
            timeout_elapsed_ms: None,
            force_kill_attempted: false,
        };
        let start = GitCommandStart {
            program: &program,
            args: &options.args,
            cwd: &options.cwd,
            env,
        };
        let child = match self.starter.start(&start) {
            Ok(child) => child,
            Err(err) => {
                running.stderr = failed_start(&program, &err).into_bytes();
                return Ok(running.result(Some(-2), None, false));
            }
        };
        let child = child.as_ref();

        let first = {
            let limit = Duration::from_millis(running.timeout_ms);
            let (wake, _timer) = cancel.with_deadline(self.clock.as_ref(), limit);
            running.wait(child, &wake, !options.let_child_finish)
        };
        // Where the token and the limit of time have both fired, the token wins.
        let by_token = match first {
            Wait::Exit(status, signal) => return Ok(running.result(status, signal, false)),
            Wait::Ended => return Ok(running.result(None, None, !child.has_exited())),
            Wait::Crossed => false,
            Wait::Woken => cancel.is_cancelled(),
        };
        if matches!(first, Wait::Woken) && !by_token {
            running.timeout_elapsed_ms = Some(running.elapsed_ms());
        }

        // No signal goes to a tree whose leader has exited; its exit event is awaited for one grace.
        let had_exited = child.has_exited();
        if !had_exited {
            child.terminate();
        }
        let mut end = running.grace(child, self.kill_grace);
        if !had_exited && matches!(end, Wait::Woken) {
            if !child.has_exited() {
                running.force_kill_attempted = true;
                child.kill();
            }
            end = running.grace(child, self.force_kill_grace);
        }
        // Behind a token only the exit of a child that had ended by itself is an answer.
        if by_token && !(had_exited && matches!(end, Wait::Exit(..))) {
            cancel.check()?;
        }
        Ok(match end {
            Wait::Exit(status, signal) => running.result(status, signal, false),
            Wait::Ended => running.result(None, None, !child.has_exited()),
            Wait::Woken | Wait::Crossed => running.result(None, None, true),
        })
    }
}

/// What ended a wait.
enum Wait {
    /// The exit: its code and its signal.
    Exit(Option<i32>, Option<i32>),
    /// The events ended without an exit.
    Ended,
    /// The wake fired: a limit, a grace or the caller's token.
    Woken,
    /// A piece crossed the limit of output.
    Crossed,
}

/// One run, from its start to its answer.
struct Running<'a> {
    clock: &'a dyn Clock,
    options: &'a GitCommandExecutionOptions,
    program: &'a str,
    timeout_ms: u64,
    started_at: i64,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    truncated: bool,
    timeout_elapsed_ms: Option<i64>,
    force_kill_attempted: bool,
}

impl Running<'_> {
    fn elapsed_ms(&self) -> i64 {
        self.clock.wall_ms() - self.started_at
    }

    /// Keeps what the child writes until something ends the wait. The wake is asked behind every
    /// piece too: a child that writes without end would hide it.
    fn wait(
        &mut self,
        child: &dyn GitCommandChild,
        wake: &CancelToken,
        ends_at_limit: bool,
    ) -> Wait {
        loop {
            let crossed = match child.next(wake) {
                Ok(ChildEvent::Stdout(piece)) => self.keep(&piece, false),
                Ok(ChildEvent::Stderr(piece)) => self.keep(&piece, true),
                Ok(ChildEvent::Exit { status, signal }) => return Wait::Exit(status, signal),
                Err(err) if err.is_cancelled() => return Wait::Woken,
                Err(_) => return Wait::Ended,
            };
            if crossed && ends_at_limit {
                return Wait::Crossed;
            }
            if wake.is_cancelled() {
                return Wait::Woken;
            }
        }
    }

    /// Waits behind a signal. The caller's token does not reach this wait.
    fn grace(&mut self, child: &dyn GitCommandChild, grace: Duration) -> Wait {
        let own = CancelToken::new();
        let (wake, _timer) = own.with_deadline(self.clock, grace);
        self.wait(child, &wake, false)
    }

    /// Keeps a piece, or drops it whole and answers true where it crosses the limit of its stream.
    /// Behind a crossing both streams keep nothing more.
    fn keep(&mut self, piece: &[u8], error_stream: bool) -> bool {
        if self.truncated {
            return false;
        }
        let limit = self.options.max_output_bytes;
        let kept = if error_stream {
            &mut self.stderr
        } else {
            &mut self.stdout
        };
        if kept.len() + piece.len() > limit.unwrap_or(DEFAULT_GIT_OUTPUT_BYTES) {
            self.truncated = true;
            return true;
        }
        kept.extend_from_slice(piece);
        false
    }

    fn result(
        &self,
        exit_code: Option<i32>,
        signal: Option<i32>,
        orphaned: bool,
    ) -> GitCommandExecutionResult {
        let duration_ms = self.elapsed_ms();
        GitCommandExecutionResult {
            binary_path: self.program.to_owned(),
            cwd: self.options.cwd.clone(),
            args: self.options.args.clone(),
            stdout: String::from_utf8_lossy(&self.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&self.stderr).into_owned(),
            exit_code,
            signal: signal.map(|number| {
                signal::signal_name(number).map_or_else(|| number.to_string(), str::to_owned)
            }),
            duration_ms,
            timed_out: self.timeout_elapsed_ms.is_some(),
            timeout_ms: Some(self.timeout_ms),
            timeout_elapsed_ms: self.timeout_elapsed_ms,
            timeout_close_delay_ms: self
                .timeout_elapsed_ms
                .map(|elapsed| (duration_ms - elapsed).max(0)),
            force_kill_attempted: Some(self.force_kill_attempted),
            orphaned: Some(orphaned),
            output_truncated: self.truncated,
        }
    }
}

/// The text of a failed start. The runner's own text is not handed on: it may name what this file
/// must not quote.
fn failed_start(program: &str, err: &RtError) -> String {
    let code = match err {
        RtError::Io(err) => io_error_code(err),
        _ => None,
    };
    code.map_or_else(
        || "Git could not be started".to_owned(),
        |code| format!("spawn {program} {code}"),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io;
    use std::sync::{Mutex, MutexGuard};

    use serde_json::{Value, json};
    use zc_rt::clock::FakeClock;
    use zc_rt::error::RtError;
    use zc_rt::signal::signal_name;
    use zc_rt::{CancelReason, CancelToken};

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/command_provider_probe.out");

    /// The time of the fake clock at which a script that has nothing more fails its case.
    const BOUND_MS: u64 = 60_000;
    const TERM: i32 = 15;
    const KILL: i32 = 9;

    /// The runner knows no error behind a start: these two rows have no counterpart to play.
    const NOT_PLAYED: [&str; 2] = [
        "start/an error behind output",
        "start/an error behind the limit of time",
    ];

    /// The one row with a second SIGTERM: the port sends one, and behind too much output it does not
    /// wait for the limit of time, so the times and the mark of that limit differ too.
    const SECOND_TERM: &str = "output/crosses, then the limit of time";

    /// One entry of a script. `queued` is answered before a fired wake is looked at, as the runner's
    /// mailbox does it; `fires` fires the caller's token first. No event and no firing: the events
    /// have ended.
    struct Beat {
        at: u64,
        queued: bool,
        fires: bool,
        event: Option<ChildEvent>,
    }

    fn beat(at: u64, event: ChildEvent) -> Beat {
        Beat {
            at,
            queued: false,
            fires: false,
            event: Some(event),
        }
    }

    fn out(at: u64, text: &str) -> Beat {
        beat(at, ChildEvent::Stdout(text.as_bytes().to_vec()))
    }

    fn exit(at: u64, status: i32) -> Beat {
        let status = Some(status);
        beat(
            at,
            ChildEvent::Exit {
                status,
                signal: None,
            },
        )
    }

    fn token(at: u64) -> Beat {
        Beat {
            at,
            queued: false,
            fires: true,
            event: None,
        }
    }

    fn ended(at: u64) -> Beat {
        Beat {
            fires: false,
            ..token(at)
        }
    }

    fn queued(beat: Beat) -> Beat {
        Beat {
            queued: true,
            ..beat
        }
    }

    fn firing(beat: Beat) -> Beat {
        Beat {
            fires: true,
            ..beat
        }
    }

    /// What a start was given: program, arguments, directory, environment.
    type Started = (String, Vec<String>, String, BTreeMap<String, String>);

    /// Every call in its order, one letter each: P program asked, E environment asked, S start,
    /// p a piece, x the exit, c the end without an exit, w the wake (the five answers of `next`
    /// count as its calls), ? has_exited, T terminate, K kill, D drop.
    #[derive(Default)]
    struct Seen {
        calls: Vec<(u64, char)>,
        starts: Vec<Started>,
    }

    struct World {
        case: String,
        clock: FakeClock,
        cancel: CancelToken,
        seen: Mutex<Seen>,
        program: RtResultOf,
        base: BTreeMap<String, String>,
        scripts: Mutex<VecDeque<Vec<Beat>>>,
        refuses: Option<fn() -> io::Error>,
        exited_at: Option<u64>,
    }

    /// The provider's answer; an error is told by its text.
    type RtResultOf = Result<Option<String>, &'static str>;

    impl World {
        fn new(case: &str, scripts: Vec<Vec<Beat>>) -> World {
            World {
                case: case.to_owned(),
                clock: FakeClock::new(1_000_000),
                cancel: CancelToken::new(),
                seen: Mutex::new(Seen::default()),
                program: Ok(Some("/invented/program".to_owned())),
                base: BTreeMap::from([("BASE".to_owned(), "1".to_owned())]),
                scripts: Mutex::new(scripts.into()),
                refuses: None,
                exited_at: None,
            }
        }

        fn seen(&self) -> MutexGuard<'_, Seen> {
            self.seen.lock().unwrap()
        }

        fn note(&self, call: char) {
            let now = self.clock.now_ms();
            self.seen().calls.push((now, call));
        }

        fn order(&self) -> String {
            self.seen().calls.iter().map(|(_, call)| *call).collect()
        }

        fn signals(&self) -> Vec<(u64, char)> {
            let calls = &self.seen().calls;
            calls
                .iter()
                .filter(|(_, call)| matches!(call, 'T' | 'K'))
                .copied()
                .collect()
        }
    }

    struct Double(Arc<World>);

    impl GitEnvironmentProvider for Double {
        fn resolve_git_binary(&self, _: &CancelToken) -> RtResult<Option<String>> {
            self.0.note('P');
            self.0
                .program
                .clone()
                .map_err(|text| RtError::Io(io::Error::other(text)))
        }

        fn create_command_env(&self) -> BTreeMap<String, String> {
            self.0.note('E');
            self.0.base.clone()
        }
    }

    impl GitCommandStarter for Double {
        fn start(&self, start: &GitCommandStart<'_>) -> RtResult<Box<dyn GitCommandChild>> {
            self.0.note('S');
            self.0.seen().starts.push((
                start.program.to_owned(),
                start.args.to_vec(),
                start.cwd.to_owned(),
                start.env.clone(),
            ));
            if let Some(refusal) = self.0.refuses {
                return Err(RtError::Io(refusal()));
            }
            let script = self.0.scripts.lock().unwrap().pop_front();
            Ok(Box::new(DoubleChild {
                world: self.0.clone(),
                script: Mutex::new(script.unwrap_or_default().into()),
            }))
        }
    }

    struct DoubleChild {
        world: Arc<World>,
        script: Mutex<VecDeque<Beat>>,
    }

    impl GitCommandChild for DoubleChild {
        fn next(&self, wake: &CancelToken) -> RtResult<ChildEvent> {
            let world = &self.world;
            let mut script = self.script.lock().unwrap();
            world.clock.advance(Duration::ZERO);
            loop {
                let now = world.clock.now_ms();
                let due = script.front().filter(|beat| beat.at <= now);
                if !due.is_some_and(|beat| beat.queued)
                    && let Err(fired) = wake.check()
                {
                    world.note('w');
                    return Err(fired);
                }
                if due.is_some()
                    && let Some(beat) = script.pop_front()
                {
                    if beat.fires {
                        world.cancel.cancel(CancelReason::User);
                    }
                    match beat.event {
                        Some(event) => {
                            let exits = matches!(event, ChildEvent::Exit { .. });
                            world.note(if exits { 'x' } else { 'p' });
                            return Ok(event);
                        }
                        None if beat.fires => continue,
                        None => {
                            world.note('c');
                            return Err(RtError::Closed);
                        }
                    }
                }
                assert!(now < BOUND_MS, "{}: nothing ended the wait", world.case);
                world.clock.advance(Duration::from_millis(1));
            }
        }

        fn has_exited(&self) -> bool {
            self.world.note('?');
            let now = self.world.clock.now_ms();
            self.world.exited_at.is_some_and(|at| at <= now)
        }

        fn terminate(&self) {
            self.world.note('T');
        }

        fn kill(&self) {
            self.world.note('K');
        }
    }

    impl Drop for DoubleChild {
        fn drop(&mut self) {
            self.world.note('D');
        }
    }

    fn provider(world: &Arc<World>, graces: (u64, u64)) -> Arc<dyn GitCommandProvider> {
        create_git_command_provider_with(
            Arc::new(Double(world.clone())),
            Arc::new(Double(world.clone())),
            Arc::new(world.clock.clone()),
            Duration::from_millis(graces.0),
            Duration::from_millis(graces.1),
        )
    }

    fn told(text: &str) -> Value {
        match text.encode_utf16().count() {
            units if units > 200 => json!({ "units": units }),
            _ => json!(text),
        }
    }

    fn or_undefined(value: Option<Value>) -> Value {
        value.unwrap_or_else(|| json!("@undefined"))
    }

    /// A result in the form of the record.
    fn tell(result: &GitCommandExecutionResult) -> Value {
        json!({
            "binaryPath": result.binary_path,
            "cwd": result.cwd,
            "args": result.args,
            "stdout": told(&result.stdout),
            "stderr": told(&result.stderr),
            "exitCode": result.exit_code,
            "signal": result.signal,
            "durationMs": result.duration_ms,
            "timedOut": result.timed_out,
            "timeoutMs": or_undefined(result.timeout_ms.map(|ms| json!(ms))),
            "timeoutElapsedMs": or_undefined(result.timeout_elapsed_ms.map(|ms| json!(ms))),
            "timeoutCloseDelayMs": or_undefined(result.timeout_close_delay_ms.map(|ms| json!(ms))),
            "forceKillAttempted": or_undefined(result.force_kill_attempted.map(|yes| json!(yes))),
            "orphaned": or_undefined(result.orphaned.map(|yes| json!(yes))),
            "outputTruncated": result.output_truncated,
        })
    }

    /// The port's own: the names are held by the rows.
    #[test]
    fn a_signal_without_a_name_is_its_number() {
        const NAMELESS: i32 = 1_000;
        assert!(signal_name(NAMELESS).is_none());
        let end = ChildEvent::Exit {
            status: None,
            signal: Some(NAMELESS),
        };
        let world = Arc::new(World::new("nameless", vec![vec![beat(1, end)]]));
        let options = GitCommandExecutionOptions::default();
        let answer = provider(&world, (10, 20)).run(&options, &world.cancel);
        assert!(answer.is_ok_and(|result| result.signal.as_deref() == Some("1000")));
    }

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    /// The steps of a row as one script for each run.
    fn scripts(given: &Value) -> Vec<Vec<Beat>> {
        let mut scripts = vec![Vec::new()];
        let mut now = 0;
        for step in given["steps"].as_array().unwrap() {
            let text = step[1].as_str().unwrap_or("");
            let event = match step[0].as_str().unwrap() {
                "at" => {
                    now = step[1].as_u64().unwrap();
                    continue;
                }
                "run" => {
                    scripts.push(Vec::new());
                    continue;
                }
                "error" | "error value" | "resolve" => continue,
                "stdout" => ChildEvent::Stdout(text.as_bytes().to_vec()),
                "stderr" => ChildEvent::Stderr(text.as_bytes().to_vec()),
                "stdout hex" => ChildEvent::Stdout(unhex(text)),
                "stderr hex" => ChildEvent::Stderr(unhex(text)),
                "stdout letters" => {
                    ChildEvent::Stdout(vec![b'a'; step[1].as_u64().unwrap() as usize])
                }
                "close" => ChildEvent::Exit {
                    status: step[1].as_i64().map(|code| code as i32),
                    signal: step[2]
                        .as_str()
                        .map(|name| if name == "SIGTERM" { TERM } else { KILL }),
                },
                other => panic!("no such step: {other}"),
            };
            scripts.last_mut().unwrap().push(beat(now, event));
        }
        scripts
    }

    fn options(given: &Value) -> GitCommandExecutionOptions {
        let command = &given["command"];
        let args = command["args"].as_array().map_or_else(
            || vec!["word".to_owned()],
            |args| {
                args.iter()
                    .map(|arg| arg.as_str().unwrap().to_owned())
                    .collect()
            },
        );
        GitCommandExecutionOptions {
            cwd: "/invented/tree".to_owned(),
            args,
            timeout_ms: command["timeoutMs"].as_u64(),
            max_output_bytes: command["maxOutputBytes"].as_u64().map(|max| max as usize),
            env: command["env"].as_object().map(|env| {
                env.iter()
                    .map(|(name, value)| {
                        let value = value.as_str().filter(|value| *value != "@undefined");
                        (name.clone(), value.map(str::to_owned))
                    })
                    .collect()
            }),
            let_child_finish: false,
        }
    }

    /// The calls of the port for each row it plays, in their order.
    fn order_of(case: &str) -> &'static str {
        match case {
            "end/clean" => "PESpppxD",
            "end/two runs and a question" => "PESxDPESxDP",
            "end/code 1"
            | "end/still running"
            | "end/a piece behind the end"
            | "output/the default, just at it"
            | "text/a letter in one piece"
            | "text/a byte that is no text" => "PESpxD",
            "end/a signal of another"
            | "end/arguments as given"
            | "end/no provider given"
            | "environment/laid over"
            | "environment/an empty one" => "PESxD",
            "output/just at the limit"
            | "output/each stream its own"
            | "text/a letter over two pieces"
            | "text/a letter over two error pieces" => "PESppxD",
            "time/ends at the first signal"
            | "time/own times, code 0 in the grace"
            | "time/a limit of 0" => "PESw?TxD",
            "time/ends at the second signal" => "PESw?Tw?KxD",
            "time/given up" | "time/closes behind the giving up" | "time/own times, given up" => {
                "PESw?Tw?KwD"
            }
            "time/output in the grace" => "PESpw?Tpw?KpxD",
            "output/a piece crosses" => "PESpp?TppxD",
            "output/an error piece crosses" => "PESpp?TpxD",
            "output/crosses and ends with code 0" => "PESp?TxD",
            "output/bytes and not letters"
            | "output/a limit of 0"
            | "output/the default, one above" => "PESpp?TxD",
            SECOND_TERM => "PESp?Tw?KwD",
            "start/an error event"
            | "start/an error, then the close"
            | "start/a value that is no error"
            | "start/spawn throws" => "PES",
            "program/none" | "program/an empty name" | "program/the provider fails" => "P",
            other => panic!("no order for {other}"),
        }
    }

    /// The row's answers, with the port's recorded deviations laid over them.
    fn expected(case: &str, row: &Value, rows: &[Value]) -> Vec<Value> {
        let mut answers = row["answers"].as_array().unwrap().clone();
        let first = &mut answers[0];
        let of = |name: &str| {
            let row = rows.iter().find(|row| row["name"] == name).unwrap();
            row["answers"][0].clone()
        };
        let not_started = "Git could not be started";
        match case {
            // The script gets an exit at the last time of the row, where the original still runs.
            "end/still running" => {
                *first = of("a piece behind the end");
                first["settled"] = json!(14_999);
                first["result"]["durationMs"] = json!(14_999);
            }
            "text/a letter over two pieces" => first["result"]["stdout"] = json!("a\u{e9}b"),
            "text/a letter over two error pieces" => first["result"]["stderr"] = json!("\u{20ac}"),
            "start/an error, then the close" | "start/a value that is no error" => {
                first["result"]["stderr"] = json!(not_started);
            }
            "start/spawn throws" => {
                *first = of("an error event");
                first["result"]["stderr"] = json!(not_started);
            }
            SECOND_TERM => {
                first["settled"] = json!(30);
                first["result"]["durationMs"] = json!(30);
                first["result"]["timedOut"] = json!(false);
                first["result"]["timeoutElapsedMs"] = json!("@undefined");
                first["result"]["timeoutCloseDelayMs"] = json!("@undefined");
            }
            _ => {}
        }
        answers
    }

    fn expected_signals(case: &str, row: &Value) -> Vec<(u64, char)> {
        if case == SECOND_TERM {
            return vec![(0, 'T'), (10, 'K')];
        }
        let log = row["log"].as_array().unwrap().iter();
        log.filter(|entry| entry[1] == "kill")
            .map(|entry| {
                let call = if entry[2] == "SIGKILL" { 'K' } else { 'T' };
                (entry[0].as_u64().unwrap(), call)
            })
            .collect()
    }

    fn answer(world: &World, answer: RtResult<GitCommandExecutionResult>) -> Value {
        let settled = world.clock.now_ms();
        match answer {
            Ok(result) => json!({ "settled": settled, "result": tell(&result) }),
            Err(RtError::Io(err)) => json!({ "settled": settled, "rejected": err.to_string() }),
            Err(_) => json!({ "settled": settled, "rejected": "another error" }),
        }
    }

    /// Names the members in which two answers differ, never their values.
    fn compare(case: &str, got: &Value, want: &Value, wrong: &mut Vec<String>) {
        for member in ["settled", "rejected"] {
            if got.get(member) != want.get(member) {
                wrong.push(format!("{case}: {member}"));
            }
        }
        let (Some(got), Some(want)) = (got["result"].as_object(), want["result"].as_object())
        else {
            if got.get("result").is_some() != want.get("result").is_some() {
                wrong.push(format!("{case}: result or error"));
            }
            return;
        };
        if got.len() != want.len() {
            wrong.push(format!("{case}: the number of members"));
        }
        for (member, value) in want {
            if got.get(member) != Some(value) {
                wrong.push(format!("{case}: {member}"));
            }
        }
    }

    #[test]
    fn every_command_goes_as_its_row() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows[0]["default_time_ms"], 15_000);
        assert_eq!(rows[0]["default_output_bytes"], 524_288);
        let mut wrong = Vec::new();
        let mut played = 0;
        for row in &rows[1..] {
            let (kind, name) = (row["kind"].as_str().unwrap(), row["name"].as_str().unwrap());
            let case = format!("{kind}/{name}");
            if NOT_PLAYED.contains(&case.as_str()) {
                continue;
            }
            played += 1;
            let given = &row["given"];
            let mut scripts = scripts(given);
            if case == "end/still running" {
                scripts[0].push(exit(14_999, 0));
            }
            let runs = scripts.len();
            let mut world = World::new(&case, scripts);
            if let Some(base) = given["base"].as_object() {
                let text = |value: &Value| value.as_str().unwrap().to_owned();
                world.base = base.iter().map(|(k, v)| (k.clone(), text(v))).collect();
            }
            match given.get("program").map(Value::as_str) {
                Some(Some("@fails")) => world.program = Err("invented: no answer"),
                Some(program) => world.program = Ok(program.map(str::to_owned)),
                None => {}
            }
            if kind == "start" {
                world.refuses = Some(if name == "an error event" {
                    || io::Error::from_raw_os_error(2)
                } else {
                    || io::Error::other("invented")
                });
            }
            let world = Arc::new(world);
            let grace = |member: &str| given["options"][member].as_u64().unwrap_or(2_000);
            let graces = (
                grace("timeoutKillGraceMs"),
                grace("timeoutForceKillGraceMs"),
            );
            let provider = provider(&world, graces);
            let options = options(given);
            let got: Vec<Value> = (0..runs)
                .map(|_| answer(&world, provider.run(&options, &world.cancel)))
                .collect();
            let steps = given["steps"].as_array().unwrap();
            if steps.iter().any(|step| step[0] == "resolve") {
                let program = provider.resolve_git_binary(&world.cancel);
                if program.ok().flatten().as_deref() != Some("/invented/program") {
                    wrong.push(format!("{case}: the program"));
                }
            }

            let want = expected(&case, row, &rows);
            if got.len() != want.len() {
                wrong.push(format!("{case}: the number of answers"));
            }
            for (got, want) in got.iter().zip(&want) {
                compare(&case, got, want, &mut wrong);
            }
            if world.order() != order_of(&case) {
                wrong.push(format!("{case}: the order of the calls {}", world.order()));
            }
            if world.signals() != expected_signals(&case, row) {
                wrong.push(format!("{case}: the times of the signals"));
            }
            let log = row["log"].as_array().unwrap().iter();
            let spawned: Vec<Started> = log
                .filter(|entry| entry[1] == "spawn")
                .map(|entry| {
                    let what = &entry[2];
                    let text = |value: &Value| value.as_str().unwrap().to_owned();
                    let env = what["env"].as_object().unwrap().iter();
                    (
                        text(&what["file"]),
                        what["args"].as_array().unwrap().iter().map(text).collect(),
                        text(&what["options"]["cwd"]),
                        env.filter(|(_, value)| *value != "@undefined")
                            .map(|(name, value)| (name.clone(), text(value)))
                            .collect(),
                    )
                })
                .collect();
            if world.seen().starts != spawned {
                wrong.push(format!("{case}: what is started"));
            }
        }
        assert_eq!((played, rows.len()), (39, 42));
        assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
    }

    /// A case of the port's own, over a limit of 100 ms, graces of 10 and 20 ms, 4 bytes of output.
    struct Own {
        name: &'static str,
        script: Vec<Beat>,
        exited_at: Option<u64>,
        finish: bool,
        order: &'static str,
        settled: u64,
        /// "cancelled", or the code and the marks of the result.
        ends: &'static str,
    }

    fn own(
        name: &'static str,
        script: Vec<Beat>,
        order: &'static str,
        settled: u64,
        ends: &'static str,
    ) -> Own {
        Own {
            name,
            script,
            exited_at: None,
            finish: false,
            order,
            settled,
            ends,
        }
    }

    fn ends(answer: &RtResult<GitCommandExecutionResult>) -> String {
        let result = match answer {
            Ok(result) => result,
            Err(RtError::Cancelled(CancelReason::User)) => return "cancelled".to_owned(),
            Err(_) => return "another error".to_owned(),
        };
        let code = result
            .exit_code
            .map_or("none".to_owned(), |code| code.to_string());
        let marks = [
            (result.signal.is_some(), " signal"),
            (result.timed_out, " timed-out"),
            (result.output_truncated, " cut"),
            (result.force_kill_attempted == Some(true), " kill-tried"),
            (result.orphaned == Some(true), " given-up"),
        ];
        let marks = marks.iter().filter(|(holds, _)| *holds);
        marks.fold(code, |text, (_, mark)| text + mark)
    }

    fn check(cases: Vec<Own>) {
        let mut wrong = Vec::new();
        for case in cases {
            let mut world = World::new(case.name, vec![case.script]);
            world.exited_at = case.exited_at;
            let world = Arc::new(world);
            let options = GitCommandExecutionOptions {
                timeout_ms: Some(100),
                max_output_bytes: Some(4),
                let_child_finish: case.finish,
                ..GitCommandExecutionOptions::default()
            };
            let answer = provider(&world, (10, 20)).run(&options, &world.cancel);
            let got = (world.order(), world.clock.now_ms(), ends(&answer));
            if got != (case.order.to_owned(), case.settled, case.ends.to_owned()) {
                wrong.push(format!("{}: {got:?}", case.name));
            }
        }
        assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
    }

    /// The port's own: no row has a token.
    #[test]
    fn a_token_ends_the_child_and_an_exit_that_is_there_wins() {
        check(vec![
            own(
                "ends in the grace",
                vec![token(5), exit(8, 0)],
                "PESw?TxD",
                8,
                "cancelled",
            ),
            own(
                "outlives both signals",
                vec![token(5)],
                "PESw?Tw?KwD",
                35,
                "cancelled",
            ),
            own(
                "the exit is there",
                vec![firing(exit(5, 0))],
                "PESxD",
                5,
                "0",
            ),
            own(
                "pieces without end",
                vec![
                    firing(out(5, "a")),
                    queued(out(5, "b")),
                    queued(out(5, "c")),
                    exit(6, 0),
                ],
                "PESp?TppxD",
                6,
                "cancelled",
            ),
            own(
                "in the grace of the limit of time",
                vec![token(105), exit(107, 0)],
                "PESw?TxD",
                107,
                "0 timed-out",
            ),
            own(
                "at one look with the limit of time",
                vec![queued(firing(out(100, "a"))), exit(101, 0)],
                "PESp?TxD",
                101,
                "cancelled",
            ),
        ]);
    }

    #[test]
    fn a_token_that_has_fired_starts_nothing() {
        let world = Arc::new(World::new("fired", vec![Vec::new()]));
        world.cancel.cancel(CancelReason::User);
        let options = GitCommandExecutionOptions::default();
        let answer = provider(&world, (10, 20)).run(&options, &world.cancel);
        assert_eq!(
            (world.order().as_str(), ends(&answer).as_str()),
            ("P", "cancelled")
        );
    }

    /// The port's own: the runner can know of an exit before it reports it.
    #[test]
    fn a_token_sends_nothing_to_a_tree_whose_leader_has_exited() {
        let exited = |case: Own| Own {
            exited_at: Some(4),
            ..case
        };
        check(vec![
            exited(own(
                "its exit comes",
                vec![token(5), exit(8, 0)],
                "PESw?xD",
                8,
                "0",
            )),
            exited(own(
                "its exit does not come",
                vec![token(5)],
                "PESw?wD",
                15,
                "cancelled",
            )),
        ]);
    }

    #[test]
    fn a_limit_sends_nothing_to_a_tree_whose_leader_has_exited() {
        let exited = |at: u64, case: Own| Own {
            exited_at: Some(at),
            ..case
        };
        check(vec![
            exited(
                99,
                own(
                    "its exit comes",
                    vec![exit(105, 0)],
                    "PESw?xD",
                    105,
                    "0 timed-out",
                ),
            ),
            exited(
                99,
                own(
                    "its exit does not come",
                    vec![],
                    "PESw?wD",
                    110,
                    "none timed-out given-up",
                ),
            ),
            exited(
                105,
                own(
                    "it exits behind the first signal",
                    vec![],
                    "PESw?Tw?wD",
                    130,
                    "none timed-out given-up",
                ),
            ),
            exited(
                0,
                own(
                    "too much output",
                    vec![out(1, "abcde"), exit(3, 0)],
                    "PESp?xD",
                    3,
                    "0 cut",
                ),
            ),
        ]);
    }

    /// The port's own: the option that lets a child finish, and a child that outlives SIGKILL
    /// behind too much output.
    #[test]
    fn too_much_output_ends_the_child_or_lets_it_finish() {
        let finish = |case: Own| Own {
            finish: true,
            ..case
        };
        check(vec![
            own(
                "outlives both signals",
                vec![out(1, "abcde")],
                "PESp?Tw?KwD",
                31,
                "none cut kill-tried given-up",
            ),
            finish(own(
                "finishes",
                vec![out(1, "abcde"), out(2, "f"), exit(50, 0)],
                "PESppxD",
                50,
                "0 cut",
            )),
            finish(own(
                "the limit of time holds",
                vec![out(1, "abcde"), exit(101, 1)],
                "PESpw?TxD",
                101,
                "1 timed-out cut",
            )),
        ]);
        let script = vec![out(1, "ab"), out(1, "cde"), out(2, "f"), exit(3, 0)];
        let world = Arc::new(World::new("kept", vec![script]));
        let options = GitCommandExecutionOptions {
            max_output_bytes: Some(4),
            let_child_finish: true,
            ..GitCommandExecutionOptions::default()
        };
        let answer = provider(&world, (10, 20)).run(&options, &world.cancel);
        assert!(answer.is_ok_and(|result| result.stdout == "ab"));
    }

    #[test]
    fn events_that_end_without_an_exit_give_up_a_child_that_may_live() {
        let case = |name, exited_at, ends| Own {
            exited_at,
            ..own(name, vec![ended(5)], "PESc?D", 5, ends)
        };
        check(vec![
            case("it lives", None, "none given-up"),
            case("it has exited", Some(4), "none"),
        ]);
    }

    /// The words are invented, and a failure names the case alone.
    #[test]
    fn no_error_text_quotes_what_the_command_holds() {
        const MARKS: [&str; 5] = [
            "marked-argument",
            "marked-value",
            "marked-output",
            "marked-place",
            "marked-refusal",
        ];
        let options = GitCommandExecutionOptions {
            cwd: "/invented/marked-place".to_owned(),
            args: vec!["marked-argument".to_owned()],
            env: Some(BTreeMap::from([(
                "INVENTED".to_owned(),
                Some("marked-value".to_owned()),
            )])),
            ..GitCommandExecutionOptions::default()
        };
        let mut texts = Vec::new();
        for (case, refusal) in [
            (
                "a start without a code",
                Some((|| io::Error::other("marked-refusal")) as fn() -> io::Error),
            ),
            (
                "a start with a code",
                Some((|| io::Error::from_raw_os_error(13)) as fn() -> io::Error),
            ),
            ("a cancelled command", None),
        ] {
            let mut world = World::new(case, vec![vec![out(1, "marked-output"), token(2)]]);
            world.refuses = refusal;
            let world = Arc::new(world);
            let text = match provider(&world, (10, 20)).run(&options, &world.cancel) {
                Ok(result) => result.stderr,
                Err(err) => err.to_string(),
            };
            texts.push((case, text));
        }
        let mut world = World::new("no program", vec![]);
        world.program = Ok(None);
        let world = Arc::new(world);
        let refused = provider(&world, (10, 20)).run(&options, &world.cancel);
        texts.push((
            "no program",
            refused.err().map_or(String::new(), |err| err.to_string()),
        ));

        let quoting: Vec<&str> = texts
            .iter()
            .filter(|(_, text)| text.is_empty() || MARKS.iter().any(|mark| text.contains(mark)))
            .map(|(case, _)| *case)
            .collect();
        assert!(quoting.is_empty(), "{quoting:?}");
        assert!(
            texts[1].1 == "spawn /invented/program EACCES",
            "the system's code"
        );
    }

    /// It is built and not asked: asking it would start a program.
    #[test]
    fn the_default_provider_is_built() {
        drop(create_git_command_provider());
    }
}
