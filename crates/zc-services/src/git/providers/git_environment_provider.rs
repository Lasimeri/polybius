//! Port of `packages/services/src/git/providers/gitEnvironmentProvider.ts` (65 lines): which `git`
//! the commands of the Git service start, and with which environment.
//!
//! IT STARTS A PROGRAM: each candidate of [`get_git_binary_candidates`] in turn with the one
//! argument `--version`; the first that ends with status 0 within
//! [`DEFAULT_GIT_DISCOVERY_TIMEOUT_MS`] is the answer. The answer is kept for the life of the
//! provider, "none found" too. It stores nothing and sends nothing.
//!
//! THE REAL START IS READ, NOT RUN: [`SystemGitStarter`] is a pass-through to
//! [`zc_rt::child::run_child_with`], and no test starts a program. It has no input (the null
//! device), its output is thrown away behind a small bound, and it is the leader of a new session.
//!
//! ONE SEARCH AT A TIME, as the original has by its one thread: a caller that comes during a search
//! waits for its answer with its own token. The lock is held for the state alone, never while a
//! program runs.
//!
//! RECORDED DEVIATIONS:
//! - A search that its caller cancels is not kept: a waiter, or the next caller, searches anew. The
//!   original has no signal here.
//! - A start that panics frees the state, and a waiter searches anew.
//! - At the limit the whole process group is ended with SIGKILL, and the next candidate is tried when
//!   it is gone. The original sends SIGTERM to the program alone and goes on at once (line 22).
//! - The child's environment is emptied first, and the one handed in is set.
//! - EVERY FAILED START IS "this candidate is not it". The original keeps the failure of a start that
//!   throws at once (not as an event), and every later call of that provider fails (the `difference`
//!   row). The port keeps no failure: where every candidate fails, the answer is "none found".
//! - `windowsHide` (line 18) has no meaning off Windows and is left out.
//!
//! No Debug: [`GitStart`], the starters and the provider. They carry the user's environment, which
//! no text of this file holds.
//!
//! Proven by the rows of lanes/t26/environment_provider_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured).

use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use zc_rt::child::{ChildSpec, KillPolicy, run_child_with};
use zc_rt::error::RtResult;
use zc_rt::{CancelToken, Clock, SystemClock};

use crate::git::config::{
    DEFAULT_GIT_DISCOVERY_TIMEOUT_MS, get_git_binary_candidates, get_git_command_env,
};

/// What the commands of the Git service ask before they start.
pub trait GitEnvironmentProvider: Send + Sync {
    /// The program to start as `git`; `None` when no candidate works. It waits for programs, and
    /// `cancel` ends the wait.
    fn resolve_git_binary(&self, cancel: &CancelToken) -> RtResult<Option<String>>;

    /// The environment of a Git command, read anew at every call.
    fn create_command_env(&self) -> BTreeMap<String, String>;
}

/// One start of a candidate.
pub struct GitStart<'a> {
    pub program: &'a str,
    pub args: &'a [&'a str],
    /// The whole environment of the child.
    pub env: &'a BTreeMap<String, String>,
    pub limit: Duration,
}

/// How a start ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitStartEnd {
    /// The exit status; `None` when a signal ended the program.
    pub status: Option<i32>,
    /// It ran into the limit of time.
    pub timed_out: bool,
}

/// Where candidates and environment come from and who starts a candidate; a test puts a double
/// here.
pub trait GitStarter: Send + Sync {
    fn candidates(&self) -> Vec<String>;

    fn environment(&self) -> BTreeMap<String, String>;

    /// Runs one candidate to its end. It heeds the token and the limit, and ends the whole group
    /// at either.
    fn start(&self, start: &GitStart<'_>, cancel: &CancelToken) -> RtResult<GitStartEnd>;
}

/// The real programs of this machine: READ, NOT RUN.
pub struct SystemGitStarter {
    /// The clock of the limit of time.
    pub clock: Arc<dyn Clock>,
}

impl GitStarter for SystemGitStarter {
    fn candidates(&self) -> Vec<String> {
        get_git_binary_candidates()
    }

    fn environment(&self) -> BTreeMap<String, String> {
        get_git_command_env()
    }

    fn start(&self, start: &GitStart<'_>, cancel: &CancelToken) -> RtResult<GitStartEnd> {
        // Nobody reads the output; what is behind the bound is read and dropped.
        let mut spec = ChildSpec::new(start.program)
            .args(start.args.iter().copied())
            .clear_env()
            .max_output(1024);
        for (name, value) in start.env {
            spec = spec.env(name.as_str(), value.as_str());
        }
        let policy = KillPolicy {
            term_to_kill: Duration::ZERO,
            ..KillPolicy::default()
        };
        let output = run_child_with(&spec, cancel, Some(start.limit), &*self.clock, &policy)?;
        Ok(GitStartEnd {
            status: output.status,
            timed_out: output.timed_out,
        })
    }
}

/// The provider over the real programs. Nothing is started before the first question.
pub fn create_git_environment_provider() -> Arc<dyn GitEnvironmentProvider> {
    create_git_environment_provider_with(Arc::new(SystemGitStarter {
        clock: Arc::new(SystemClock::new()),
    }))
}

/// [`create_git_environment_provider`] over another starter.
pub fn create_git_environment_provider_with(
    starter: Arc<dyn GitStarter>,
) -> Arc<dyn GitEnvironmentProvider> {
    Arc::new(CachedGitEnvironmentProvider::new(starter))
}

struct CachedGitEnvironmentProvider {
    starter: Arc<dyn GitStarter>,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The answer, "none found" among them, once there is one.
    kept: Option<Option<String>>,
    /// Whether a caller searches now.
    searching: bool,
    /// How many callers wait for it.
    waiting: usize,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The turn of the caller that searches; it ends when this is dropped, also by a panic.
struct Turn<'a>(&'a Shared);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.searching = false;
        if state.waiting > 0 {
            self.0.changed.notify_all();
        }
    }
}

impl CachedGitEnvironmentProvider {
    fn new(starter: Arc<dyn GitStarter>) -> Self {
        Self {
            starter,
            shared: Arc::default(),
        }
    }

    fn search(&self, cancel: &CancelToken) -> RtResult<Option<String>> {
        let env = self.starter.environment();
        for candidate in self.starter.candidates() {
            let start = GitStart {
                program: &candidate,
                args: &["--version"],
                env: &env,
                limit: Duration::from_millis(DEFAULT_GIT_DISCOVERY_TIMEOUT_MS),
            };
            let end = self.starter.start(&start, cancel);
            // A program that the token ended says nothing about its candidate.
            cancel.check()?;
            if end.is_ok_and(|end| end.status == Some(0) && !end.timed_out) {
                return Ok(Some(candidate));
            }
        }
        Ok(None)
    }
}

impl GitEnvironmentProvider for CachedGitEnvironmentProvider {
    fn resolve_git_binary(&self, cancel: &CancelToken) -> RtResult<Option<String>> {
        let shared = Arc::clone(&self.shared);
        // The token calls this with its own lock released.
        let _wake = cancel.on_cancel(move |_| {
            drop(shared.lock());
            shared.changed.notify_all();
        });
        let mut state = self.shared.lock();
        loop {
            if let Some(kept) = &state.kept {
                return Ok(kept.clone());
            }
            cancel.check()?;
            if !state.searching {
                break;
            }
            state.waiting += 1;
            state = self
                .shared
                .changed
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.waiting -= 1;
        }
        state.searching = true;
        drop(state);
        let _turn = Turn(&self.shared);
        let answer = self.search(cancel)?;
        self.shared.lock().kept = Some(answer.clone());
        Ok(answer)
    }

    fn create_command_env(&self) -> BTreeMap<String, String> {
        self.starter.environment()
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread;
    use std::time::Instant;

    use serde_json::{Value, json};
    use zc_rt::CancelReason;
    use zc_rt::error::RtError;

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/environment_provider_probe.out");
    /// The limit of every wait of these tests.
    const LIMIT: Duration = Duration::from_secs(10);

    /// How the start with this number ends.
    type Script = Box<dyn Fn(usize, &str, &CancelToken) -> RtResult<GitStartEnd> + Send + Sync>;

    #[derive(Default)]
    struct Seen {
        starts: Vec<Value>,
        limits: Vec<u128>,
        lists: usize,
        environments: usize,
    }

    struct Double {
        candidates: Vec<String>,
        script: Script,
        seen: Mutex<Seen>,
    }

    impl Double {
        fn new(candidates: &[&str], script: Script) -> Arc<Self> {
            Arc::new(Self {
                candidates: candidates.iter().map(|name| name.to_string()).collect(),
                script,
                seen: Mutex::default(),
            })
        }

        fn seen(&self) -> MutexGuard<'_, Seen> {
            self.seen.lock().expect("no test panics under this lock")
        }
    }

    impl GitStarter for Double {
        fn candidates(&self) -> Vec<String> {
            self.seen().lists += 1;
            self.candidates.clone()
        }

        fn environment(&self) -> BTreeMap<String, String> {
            let mut seen = self.seen();
            seen.environments += 1;
            let token = format!("environment {}", seen.environments);
            BTreeMap::from([("TOKEN".to_string(), token)])
        }

        fn start(&self, start: &GitStart<'_>, cancel: &CancelToken) -> RtResult<GitStartEnd> {
            let number = {
                let mut seen = self.seen();
                seen.starts
                    .push(json!([start.program, start.args, start.env["TOKEN"]]));
                seen.limits.push(start.limit.as_millis());
                seen.starts.len() - 1
            };
            (self.script)(number, start.program, cancel)
        }
    }

    fn status(status: i32) -> RtResult<GitStartEnd> {
        Ok(GitStartEnd {
            status: Some(status),
            timed_out: false,
        })
    }

    fn refused() -> RtResult<GitStartEnd> {
        Err(RtError::Io(io::Error::from(io::ErrorKind::NotFound)))
    }

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn list<'a>(row: &'a Value, member: &str) -> &'a Vec<Value> {
        row[member].as_array().expect("a list")
    }

    fn candidates(row: &Value) -> Vec<&str> {
        list(row, "candidates")
            .iter()
            .map(|name| name.as_str().expect("a name"))
            .collect()
    }

    /// The ends of a row's starts. A status that comes behind the limit is the late end of the same
    /// program: it stays a program that ran into its limit.
    fn ends(row: &Value) -> Vec<Option<GitStartEnd>> {
        let mut ends: Vec<Option<GitStartEnd>> = Vec::new();
        for step in list(row, "steps") {
            let given = step[1].as_i64().map(|status| status as i32);
            let end = match step[0].as_str().expect("a step") {
                "call" => continue,
                "error" => None,
                "status" | "signal" => Some(GitStartEnd {
                    status: given,
                    timed_out: false,
                }),
                "limit" => Some(GitStartEnd {
                    status: None,
                    timed_out: true,
                }),
                other => panic!("no such step: {other}"),
            };
            match step[2].as_u64().map(|number| number as usize) {
                Some(number) if number < ends.len() => {
                    ends[number].as_mut().expect("a program that ran").status = given;
                }
                _ => ends.push(end),
            }
        }
        ends
    }

    #[test]
    fn every_search_answers_as_its_row() {
        let rows = rows("search");
        assert_eq!(rows.len(), 14);
        let mut wrong = Vec::new();
        for row in &rows {
            let ends = ends(row);
            let double = Double::new(
                &candidates(row),
                Box::new(move |number, _, _| match ends.get(number) {
                    Some(Some(end)) => Ok(*end),
                    _ => refused(),
                }),
            );
            let provider = create_git_environment_provider_with(double.clone());
            let programs: Vec<Value> = list(row, "answers")
                .iter()
                .map(|_| match provider.resolve_git_binary(&CancelToken::new()) {
                    Ok(program) => json!(program),
                    Err(_) => json!("failed"),
                })
                .collect();
            let wanted: Vec<Value> = list(row, "answers")
                .iter()
                .map(|answer| answer["program"].clone())
                .collect();
            let starts: Vec<Value> = list(row, "starts")
                .iter()
                .map(|start| json!([start["program"], start["args"], start["environment"]]))
                .collect();
            let seen = double.seen();
            if programs != wanted
                || seen.starts != starts
                || json!(seen.limits.iter().map(|&ms| ms as u64).collect::<Vec<_>>())
                    != row["timers"]
                || json!(seen.lists) != row["lists"]
                || json!(seen.environments) != row["environments"]
            {
                wrong.push(row["name"].as_str().expect("a name"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn a_start_that_throws_is_not_the_candidate_where_the_original_keeps_the_failure() {
        let rows = rows("difference");
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        let refuses = row["refuses"][0].as_str().expect("a name").to_string();
        let double = Double::new(
            &candidates(row),
            Box::new(move |_, program, _| {
                if program == refuses {
                    refused()
                } else {
                    status(0)
                }
            }),
        );
        let provider = create_git_environment_provider_with(double.clone());
        for answer in list(row, "answers") {
            assert!(answer["failed"] == true, "the original fails at every call");
            assert!(
                told(&*provider, &CancelToken::new()) == "program candidate-b",
                "the port tries the next candidate and keeps it"
            );
        }
        assert_eq!(double.seen().starts.len(), 2);
    }

    #[test]
    fn the_environment_of_a_command_is_read_at_every_call() {
        let rows = rows("environment");
        assert_eq!(rows.len(), 1);
        let double = Double::new(&[], Box::new(|_, _, _| refused()));
        let provider = create_git_environment_provider_with(double);
        for answer in list(&rows[0], "answers") {
            assert!(json!(provider.create_command_env()) == *answer);
        }
    }

    /// What a question answers, as a word.
    fn told(provider: &dyn GitEnvironmentProvider, cancel: &CancelToken) -> String {
        match catch_unwind(AssertUnwindSafe(|| provider.resolve_git_binary(cancel))) {
            Ok(Ok(Some(program))) => format!("program {program}"),
            Ok(Ok(None)) => "none found".to_string(),
            Ok(Err(RtError::Cancelled(CancelReason::User))) => "cancelled".to_string(),
            Ok(Err(_)) => "failed".to_string(),
            Err(_) => "panicked".to_string(),
        }
    }

    /// Asks on a thread of its own.
    fn ask(provider: &Arc<CachedGitEnvironmentProvider>, cancel: &CancelToken) -> Receiver<String> {
        let (sender, answer) = mpsc::channel();
        let (provider, cancel) = (Arc::clone(provider), cancel.clone());
        thread::spawn(move || sender.send(told(&*provider, &cancel)));
        answer
    }

    fn answer_of(answer: &Receiver<String>) -> String {
        answer
            .recv_timeout(LIMIT)
            .expect("an answer within the limit")
    }

    /// Returns when `count` callers wait for a search.
    fn until_waiting(provider: &CachedGitEnvironmentProvider, count: usize) {
        let begun = Instant::now();
        while provider.shared.lock().waiting != count {
            assert!(begun.elapsed() < LIMIT, "{count} callers do not wait");
            thread::yield_now();
        }
    }

    /// A provider whose first start says that it runs and then stays until the sender lets it go,
    /// at most for the limit; `first` is how it ends then. Every later start ends well.
    fn held(
        first: impl Fn() -> RtResult<GitStartEnd> + Send + Sync + 'static,
    ) -> (
        Arc<CachedGitEnvironmentProvider>,
        Arc<Double>,
        Receiver<()>,
        Sender<()>,
    ) {
        let (runs, running) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let released = Mutex::new(released);
        let double = Double::new(
            &["candidate-a"],
            Box::new(move |number, _, cancel| {
                if number > 0 {
                    return status(0);
                }
                // The token lets it go too, as it ends a program.
                let (stop, stopped) = mpsc::channel();
                let _guard = cancel.on_cancel(move |_| {
                    let _ = stop.send(());
                });
                let _ = runs.send(());
                let released = released.lock().expect("one start is held");
                let begun = Instant::now();
                while begun.elapsed() < LIMIT {
                    if stopped.try_recv().is_ok() || released.try_recv().is_ok() {
                        break;
                    }
                    thread::yield_now();
                }
                drop(released);
                first()
            }),
        );
        let provider = Arc::new(CachedGitEnvironmentProvider::new(double.clone()));
        (provider, double, running, release)
    }

    #[test]
    fn callers_during_a_search_share_it() {
        let (provider, double, running, release) = held(|| status(0));
        let first = ask(&provider, &CancelToken::new());
        running.recv_timeout(LIMIT).expect("the start runs");
        let others = [(); 2].map(|_| ask(&provider, &CancelToken::new()));
        until_waiting(&provider, 2);
        release.send(()).expect("the start is held");
        for answer in [&first, &others[0], &others[1]] {
            assert_eq!(answer_of(answer), "program candidate-a");
        }
        let seen = double.seen();
        assert_eq!((seen.lists, seen.starts.len()), (1, 1));
    }

    #[test]
    fn a_cancelled_search_is_not_kept() {
        // The program that the token ended reports a good end: it still says nothing.
        let (provider, double, running, _release) = held(|| status(0));
        let cancel = CancelToken::new();
        let first = ask(&provider, &cancel);
        running.recv_timeout(LIMIT).expect("the start runs");
        let waiter = ask(&provider, &CancelToken::new());
        until_waiting(&provider, 1);
        cancel.cancel(CancelReason::User);
        assert_eq!(answer_of(&first), "cancelled");
        assert_eq!(answer_of(&waiter), "program candidate-a");
        let seen = double.seen();
        assert_eq!((seen.lists, seen.starts.len()), (2, 2));
    }

    #[test]
    fn a_waiter_heeds_its_own_token_and_the_search_goes_on() {
        let (provider, double, running, release) = held(|| status(0));
        let first = ask(&provider, &CancelToken::new());
        running.recv_timeout(LIMIT).expect("the start runs");
        let cancel = CancelToken::new();
        let waiter = ask(&provider, &cancel);
        until_waiting(&provider, 1);
        cancel.cancel(CancelReason::User);
        assert_eq!(answer_of(&waiter), "cancelled");
        release.send(()).expect("the start is held");
        assert_eq!(answer_of(&first), "program candidate-a");
        assert_eq!(double.seen().starts.len(), 1);
    }

    #[test]
    fn a_start_that_panics_frees_the_state() {
        let (provider, double, running, release) = held(|| resume_unwind(Box::new("invented")));
        let first = ask(&provider, &CancelToken::new());
        running.recv_timeout(LIMIT).expect("the start runs");
        let waiter = ask(&provider, &CancelToken::new());
        until_waiting(&provider, 1);
        release.send(()).expect("the start is held");
        assert_eq!(answer_of(&first), "panicked");
        assert_eq!(answer_of(&waiter), "program candidate-a");
        assert_eq!(double.seen().starts.len(), 2);
    }
}
