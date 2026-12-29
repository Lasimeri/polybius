//! Port of `packages/services/src/runtime-tools/runtimeLoginShellEnvCapture.ts` (246 lines): the
//! environment that a user's login shell builds out of the user's own files, taken once, for a
//! program that was not started from a shell.
//!
//! WHAT IS STARTED. The first of `SHELL` of the environment handed in, /bin/zsh, /bin/bash and
//! /bin/sh that may be executed, or the path that a caller hands in, taken as it is, also where it
//! is not absolute. Its arguments are `-ilc` (for a path that ends in /zsh or /bash) or `-lc`, and
//! one constant text: a mark, `env -0`, a mark. Of a user nothing but the shell's path is in it.
//! The child's environment is the one handed in with the system's directories in front of PATH,
//! TERM=dumb and CI=1.
//!
//! AN ENVIRONMENT IS A SECRET. [`LoginShellEnvSnapshot`], [`LoginShellStart`], [`LoginShellEnd`]
//! and [`LoginShellCapture`] hold one, or the output that one is cut out of: none has a debug
//! text. What the shell prints outside the two marks (a greeting, an error of the user's own
//! files) is dropped unread. The original logs nothing and answers null for every failure; the
//! port logs nothing and answers `None`. A [`LoginShellFailure`] holds a kind, a limit, an exit
//! status or a signal, and nothing that a shell wrote. Nothing is written to a file.
//!
//! THE END OF THE SHELL. At the limit of time and at the caller's token the whole group is ended.
//! Behind a clean exit a process that the user's profile started and that has let go of the pipes
//! is left alone, as in the original: it is the user's own (an agent for keys, say), and the
//! snapshot holds its address.
//!
//! WHAT THE REAL START SETS, and nothing else ([`SystemLoginShellExecutor`], NOT TESTED):
//! - the shell and its arguments as a list, never a text for another shell;
//! - an empty environment and then the one handed in: nothing of the process's own reaches it;
//! - no input: the null device (`launch` of crates/zc-rt/src/child.rs), the original's "ignore";
//! - a new session (`setsid`, the default of `ChildSpec`), as node's `detached` gives. An
//!   interactive shell that kept the program's terminal could write over the user's screen and
//!   read the user's keys through /dev/tty, so `process_group(false)` is never set here;
//! - the limit, the token, the bound of the output, and SIGKILL at once behind SIGTERM, because
//!   an interactive shell can ignore the latter. The original sends SIGKILL alone;
//! - no directory: the shell starts in the program's own.
//!
//! Whether a shell may be executed is `access` with X_OK (`zc_libs::fsx::can_execute`), as in the
//! original.
//!
//! THREADS. The file starts none (crates/zc-rt has its own for a child). Its one lock is that of
//! [`LoginShellEnvCache`], a state with a condition variable, held for the state alone. The
//! longest that a second caller waits is the first one's run: the limit of 4 s, at most 5 s until
//! crates/zc-rt gives up on a shell that does not die, and 1 s for its pipes (`KillPolicy`; read,
//! not probed). Behind a cancelled first caller its own run comes on top.
//!
//! RECORDED DEVIATIONS:
//! - The Sync function goes the same road as the other. The original's execFileSync gives the
//!   shell no group of its own and passes its standard error on to the program's (read, not
//!   probed), where it would write over the screen of a terminal program.
//! - The caller's token, which the original does not have. When it fires the answer is
//!   `Err(Cancelled)`, never `None`.
//! - The output is decoded whole, as `toString("utf8")` decodes: what is no UTF-8 becomes U+FFFD.
//!   The original decodes each chunk by itself, so a character that is cut between two chunks is
//!   damaged there (row `character-cut`). The bytes are counted raw; the original counts those of
//!   the decoded text.
//! - A process that still holds a pipe behind a clean exit is ended with its group one second
//!   later, and the snapshot stands, because both marks were read. The original waits until its
//!   limit, ends the group and answers null. The snapshot can hold the address of a process that
//!   was ended there.
//! - Too much output (2 MiB, both streams together) is told behind the end of the shell and not at
//!   the byte that is too many. The answer is `None` in both.
//! - `VITEST` is read from the environment handed in; the original's Sync reads the process's.
//! - The variables are ordered by name, not by their place in the output.
//! - An executor that heeds neither the token nor the limit holds its caller; the original's race
//!   leaves it behind.
//!
//! KEPT FROM THE ORIGINAL, each by its row: a value that ends in the start mark drops every
//! variable before it (`value-ends-with-the-start`); a variable named `__proto__` is lost
//! (`names-of-an-object`).
//!
//! On win32 the answer is `None`, as in the original, whose other win32 lines (78 and 101) cannot
//! be reached from there: nothing of the file is left out.
//!
//! Proven by the 71 rows of lanes/t26/login_shell_env_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured). No test starts a program or asks for a real shell.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::time::Duration;

use zc_rt::CancelToken;
use zc_rt::child::{ChildSpec, KillPolicy, run_child_with};
use zc_rt::error::{RtError, RtResult};

use super::runtime_tool_resolver::prepend_path_entries;

/// How long a login shell may run (4,000 ms) when a caller names no limit.
pub const DEFAULT_LOGIN_SHELL_TIMEOUT: Duration = Duration::from_millis(4_000);

/// How many bytes a login shell may write, both streams together.
const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;

/// The variables that a login shell ended up with. No debug text: they are a user's secrets.
#[derive(Clone, PartialEq, Eq)]
pub struct LoginShellEnvSnapshot {
    /// Each variable by its name.
    pub variables: BTreeMap<String, String>,
}

/// One start of a login shell. No debug text: it holds an environment.
#[derive(Clone, PartialEq, Eq)]
pub struct LoginShellStart {
    /// The shell.
    pub program: String,
    /// Its arguments, one by one.
    pub args: Vec<String>,
    /// The whole environment of the child; nothing of the process's own is added.
    pub env: BTreeMap<String, String>,
    /// After how long the shell's whole group is ended.
    pub timeout: Duration,
    /// How many bytes both streams together may hold.
    pub max_output_bytes: usize,
}

/// How a login shell ended. No debug text: its output holds an environment.
pub struct LoginShellEnd {
    /// The exit status, when the shell exited by itself.
    pub status: Option<i32>,
    /// The signal that ended it.
    pub signal: Option<i32>,
    /// Whether it was ended at the limit of time.
    pub timed_out: bool,
    /// Whether an executor dropped output beyond its bound.
    pub truncated: bool,
    /// What it wrote to its standard output.
    pub stdout: Vec<u8>,
    /// How many bytes it wrote to its standard error, which nobody reads.
    pub stderr_bytes: usize,
}

/// Who asks for shells and starts them; a test puts a double here.
pub trait LoginShellExecutor: Send + Sync {
    /// Whether this process may execute what stands at `path`.
    fn is_executable(&self, path: &str) -> bool;

    /// Runs one shell to its end. It heeds the token and the limit of `start`, and ends the
    /// shell's whole group at either.
    fn execute(&self, start: &LoginShellStart, cancel: &CancelToken) -> RtResult<LoginShellEnd>;
}

/// The real shells of this machine. NOT TESTED: no test may start a program or ask for a real
/// shell. The file's header says what a start sets, and why.
pub struct SystemLoginShellExecutor {
    /// The clock of the limit of time.
    pub clock: std::sync::Arc<dyn zc_rt::Clock>,
}

impl LoginShellExecutor for SystemLoginShellExecutor {
    fn is_executable(&self, path: &str) -> bool {
        zc_libs::fsx::can_execute(path.as_ref())
    }

    fn execute(&self, start: &LoginShellStart, cancel: &CancelToken) -> RtResult<LoginShellEnd> {
        let mut spec = ChildSpec::new(start.program.as_str())
            .args(start.args.iter().cloned())
            .clear_env()
            .max_output(start.max_output_bytes);
        for (name, value) in &start.env {
            spec = spec.env(name.as_str(), value.as_str());
        }
        let policy = KillPolicy {
            term_to_kill: Duration::ZERO,
            ..KillPolicy::default()
        };
        let output = run_child_with(&spec, cancel, Some(start.timeout), &*self.clock, &policy)?;
        Ok(LoginShellEnd {
            status: output.status,
            signal: output.signal,
            timed_out: output.timed_out,
            truncated: output.truncated,
            stdout: output.stdout,
            stderr_bytes: output.stderr.len(),
        })
    }
}

/// Why there is no snapshot. It holds nothing that the shell wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginShellFailure {
    /// The shell could not be started.
    NotStarted(io::ErrorKind),
    /// It was ended at its limit of time.
    TimedOut(Duration),
    /// It wrote more than this many bytes.
    TooMuchOutput(usize),
    /// It ended with another status than 0, or by a signal.
    Exited {
        /// The exit status.
        status: Option<i32>,
        /// The signal's number.
        signal: Option<i32>,
    },
}

impl fmt::Display for LoginShellFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("login shell environment capture ")?;
        match self {
            LoginShellFailure::NotStarted(kind) => write!(f, "could not start: {kind}"),
            LoginShellFailure::TimedOut(limit) => {
                write!(f, "timed out after {}ms", limit.as_millis())
            }
            LoginShellFailure::TooMuchOutput(limit) => write!(f, "exceeded {limit} bytes"),
            LoginShellFailure::Exited { status, signal } => {
                let or = |number: &Option<i32>, none: &str| {
                    number.map_or_else(|| none.to_string(), |number| number.to_string())
                };
                let (code, signal) = (or(status, "null"), or(signal, "none"));
                write!(f, "exited with code {code}, signal {signal}")
            }
        }
    }
}

impl std::error::Error for LoginShellFailure {}

/// Which shell a capture starts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoginShellChoice<'a> {
    /// The first that may be executed: `SHELL`, /bin/zsh, /bin/bash, /bin/sh.
    ByRule,
    /// None: there is no snapshot.
    Nobody,
    /// The one at this path; an empty path is none.
    At(&'a str),
}

/// What a capture is asked for. No debug text: it holds an environment.
#[derive(Clone, Copy)]
pub struct LoginShellCapture<'a> {
    /// The environment that the shell starts from.
    pub base_env: &'a BTreeMap<String, String>,
    /// The platform, by node's name.
    pub platform: &'a str,
    /// The shell.
    pub shell: LoginShellChoice<'a>,
    /// The limit of time.
    pub timeout: Duration,
}

/// PATH for the shell: the directories of the system in front of `current_path`.
pub fn build_shell_bootstrap_path(current_path: Option<&str>) -> String {
    bootstrap_path(zc_libs::node_os::platform(), current_path)
}

fn bootstrap_path(platform: &str, current_path: Option<&str>) -> String {
    let system = if platform == "darwin" {
        "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin"
    } else {
        "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
    };
    let entries: Vec<String> = system.split(':').map(str::to_string).collect();
    prepend_path_entries(current_path, &entries)
}

fn resolve_shell(
    base_env: &BTreeMap<String, String>,
    executor: &dyn LoginShellExecutor,
) -> Option<String> {
    let own = base_env.get("SHELL").map_or("", String::as_str);
    [own, "/bin/zsh", "/bin/bash", "/bin/sh"]
        .into_iter()
        .find(|candidate| !candidate.is_empty() && executor.is_executable(candidate))
        .map(str::to_string)
}

/// The marks around the environment. The shell writes each with a NUL behind it.
const START_MARK: &str = "__ZCODE_LOGIN_ENV_START__";
const END_MARK: &str = "__ZCODE_LOGIN_ENV_END__";

fn login_shell_args(shell_path: &str) -> Vec<String> {
    let reads_its_interactive_files = shell_path.ends_with("/zsh") || shell_path.ends_with("/bash");
    let flags = if reads_its_interactive_files {
        "-ilc"
    } else {
        "-lc"
    };
    let command = format!(r"printf '%s\0' '{START_MARK}'; env -0; printf '%s\0' '{END_MARK}'");
    vec![flags.to_string(), command]
}

/// What stands between the last start mark and the last end mark; `None` when they do not stand
/// in that order.
fn cut_snapshot(output: &str) -> Option<LoginShellEnvSnapshot> {
    let start_mark = format!("{START_MARK}\0");
    let start = output.rfind(&start_mark)?;
    let end = output.rfind(&format!("{END_MARK}\0"))?;
    let between = output.get(start + start_mark.len()..end)?;
    let variables = between
        .split('\0')
        .filter_map(|entry| entry.split_once('='))
        .map(|(name, value)| (name.trim_matches(zc_json::number::is_js_whitespace), value))
        // `__proto__` is no variable of a JavaScript object: the original loses it.
        .filter(|(name, _)| is_variable_name(name) && *name != "__proto__")
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    Some(LoginShellEnvSnapshot { variables })
}

/// `^[A-Za-z_][A-Za-z0-9_]*$`
fn is_variable_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && name
            .chars()
            .all(|unit| unit.is_ascii_alphanumeric() || unit == '_')
}

/// The output of a shell that ended well.
fn read_end(
    ended: RtResult<LoginShellEnd>,
    start: &LoginShellStart,
) -> Result<Vec<u8>, LoginShellFailure> {
    let end = ended.map_err(|error| {
        LoginShellFailure::NotStarted(match error {
            RtError::Io(error) => error.kind(),
            _ => io::ErrorKind::Other,
        })
    })?;
    if end.timed_out {
        return Err(LoginShellFailure::TimedOut(start.timeout));
    }
    if end.truncated || end.stdout.len() + end.stderr_bytes > start.max_output_bytes {
        return Err(LoginShellFailure::TooMuchOutput(start.max_output_bytes));
    }
    if end.status != Some(0) {
        return Err(LoginShellFailure::Exited {
            status: end.status,
            signal: end.signal,
        });
    }
    Ok(end.stdout)
}

/// Starts the login shell and takes its environment. `None`: there is no shell to start, or it
/// gave no snapshot, for whatever reason. `Err` is the caller's own cancellation alone.
pub fn capture_login_shell_env_snapshot(
    options: &LoginShellCapture<'_>,
    executor: &dyn LoginShellExecutor,
    cancel: &CancelToken,
) -> RtResult<Option<LoginShellEnvSnapshot>> {
    cancel.check()?;
    let base_env = options.base_env;
    let in_a_test_run = base_env
        .get("VITEST")
        .is_some_and(|value| !value.is_empty());
    if options.platform == "win32" || in_a_test_run {
        return Ok(None);
    }
    let program = match options.shell {
        LoginShellChoice::ByRule => resolve_shell(base_env, executor),
        LoginShellChoice::Nobody => None,
        LoginShellChoice::At(path) => Some(path.to_string()).filter(|path| !path.is_empty()),
    };
    let Some(program) = program else {
        return Ok(None);
    };
    let mut env = base_env.clone();
    let path = build_shell_bootstrap_path(base_env.get("PATH").map(String::as_str));
    for (name, value) in [("PATH", path.as_str()), ("TERM", "dumb"), ("CI", "1")] {
        env.insert(name.to_string(), value.to_string());
    }
    let start = LoginShellStart {
        args: login_shell_args(&program),
        program,
        env,
        timeout: options.timeout,
        max_output_bytes: MAX_OUTPUT_BYTES,
    };
    let ended = executor.execute(&start, cancel);
    // A run that the token ended is no failure of the shell, whatever the executor made of it.
    cancel.check()?;
    Ok(match read_end(ended, &start) {
        Ok(output) => cut_snapshot(&String::from_utf8_lossy(&output)),
        Err(_) => None,
    })
}

/// The original's `captureLoginShellEnvSnapshotSync`: one capture, kept for the life of the
/// process by whoever owns this value. No debug text: it holds an environment.
///
/// `None` is kept too, as in the original. Its cost: one slow or broken start of the shell leaves
/// the program without the user's environment until it is started again. A cancellation is never
/// kept.
///
/// ONE SHELL, WHOEVER ASKS. The original has one thread, so a second call cannot come while the
/// first shell runs. Here a second caller waits for the first one's answer and starts nothing;
/// behind a first caller that was cancelled or panicked, the next one starts its own. The form is
/// a state and a condition variable; the lock is held for the state alone, never while a shell
/// runs. A caller waits with its own token.
pub struct LoginShellEnvCache {
    executor: std::sync::Arc<dyn LoginShellExecutor>,
    shared: std::sync::Arc<CacheShared>,
}

#[derive(Default)]
struct CacheShared {
    state: std::sync::Mutex<CacheState>,
    changed: std::sync::Condvar,
}

#[derive(Default)]
struct CacheState {
    /// The answer, `None` among them, once there is one.
    kept: Option<Option<LoginShellEnvSnapshot>>,
    /// Whether a caller runs a shell now.
    running: bool,
    /// How many callers wait for it.
    waiting: usize,
}

impl CacheShared {
    fn lock(&self) -> std::sync::MutexGuard<'_, CacheState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The turn of the caller that runs the shell; it ends when this is dropped, also by a panic.
struct CacheTurn<'a>(&'a CacheShared);

impl Drop for CacheTurn<'_> {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.running = false;
        if state.waiting > 0 {
            self.0.changed.notify_all();
        }
    }
}

impl LoginShellEnvCache {
    /// Nothing is started before the first [`LoginShellEnvCache::capture`].
    pub fn new(executor: std::sync::Arc<dyn LoginShellExecutor>) -> LoginShellEnvCache {
        LoginShellEnvCache {
            executor,
            shared: std::sync::Arc::default(),
        }
    }

    /// The kept answer, or that of a shell started now from `base_env`, which only the first
    /// caller's counts.
    pub fn capture(
        &self,
        base_env: &BTreeMap<String, String>,
        cancel: &CancelToken,
    ) -> RtResult<Option<LoginShellEnvSnapshot>> {
        let shared = std::sync::Arc::clone(&self.shared);
        // The token calls this with its own lock released (cancel.rs, lines 86 to 97).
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
            if !state.running {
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
        state.running = true;
        drop(state);
        let _turn = CacheTurn(&self.shared);
        let options = LoginShellCapture {
            base_env,
            platform: zc_libs::node_os::platform(),
            shell: LoginShellChoice::ByRule,
            timeout: DEFAULT_LOGIN_SHELL_TIMEOUT,
        };
        let answer = capture_login_shell_env_snapshot(&options, &*self.executor, cancel)?;
        self.shared.lock().kept = Some(answer.clone());
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::thread;
    use std::time::Instant;

    use serde_json::Value;
    use zc_rt::CancelReason;

    use super::*;

    const START: &str = "__ZCODE_LOGIN_ENV_START__\0";
    const END: &str = "__ZCODE_LOGIN_ENV_END__\0";
    /// The limit of every wait of a test.
    const LONG: Duration = Duration::from_secs(10);

    /// Every shell is there; a start is the closure's.
    struct Scripted<F>(F);

    impl<F> LoginShellExecutor for Scripted<F>
    where
        F: Fn() -> RtResult<LoginShellEnd> + Send + Sync,
    {
        fn is_executable(&self, _: &str) -> bool {
            true
        }

        fn execute(&self, _: &LoginShellStart, _: &CancelToken) -> RtResult<LoginShellEnd> {
            (self.0)()
        }
    }

    /// A cache whose shell runs until it is told to end.
    struct Held {
        cache: LoginShellEnvCache,
        starts: Arc<AtomicUsize>,
        entered: mpsc::Receiver<()>,
        release: mpsc::Sender<()>,
    }

    fn held() -> Held {
        let starts = Arc::new(AtomicUsize::new(0));
        let (enter, entered) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let (count, released) = (Arc::clone(&starts), Mutex::new(released));
        let executor = Scripted(move || {
            count.fetch_add(1, Ordering::SeqCst);
            let _ = enter.send(());
            let _ = released.lock().expect("a lock").recv_timeout(LONG);
            Ok(clean(good()))
        });
        Held {
            cache: LoginShellEnvCache::new(Arc::new(executor)),
            starts,
            entered,
            release,
        }
    }

    impl Held {
        /// Whether a second caller came to wait, within the limit.
        fn somebody_waits(&self) -> bool {
            let begun = Instant::now();
            while begun.elapsed() < LONG {
                if self.cache.shared.lock().waiting == 1 {
                    return true;
                }
                thread::yield_now();
            }
            false
        }
    }

    #[test]
    fn two_callers_start_one_shell() {
        let held = held();
        let ask = || held.cache.capture(&BTreeMap::new(), &CancelToken::new());
        let (waited, first, second) = thread::scope(|scope| {
            let first = scope.spawn(ask);
            held.entered.recv_timeout(LONG).expect("the first shell");
            let second = scope.spawn(ask);
            let waited = held.somebody_waits();
            let _ = held.release.send(());
            (waited, first.join(), second.join())
        });
        assert!(waited, "the second caller waits");
        let expected = answer_to(Ok(clean(good())));
        assert!(expected.is_some(), "the double's output is a snapshot");
        for (name, answer) in [("first", first), ("second", second)] {
            let answer = answer.expect("no panic");
            assert!(answer.is_ok_and(|answer| answer == expected), "the {name}");
        }
        assert_eq!(held.starts.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_caller_that_waits_heeds_its_own_token() {
        let held = held();
        let token = CancelToken::new();
        let (told, answered) = mpsc::channel();
        let (cache, waiter) = (&held.cache, token.clone());
        let (waited, second, first) = thread::scope(|scope| {
            let first = scope.spawn(|| cache.capture(&BTreeMap::new(), &CancelToken::new()));
            held.entered.recv_timeout(LONG).expect("the first shell");
            scope.spawn(move || told.send(cache.capture(&BTreeMap::new(), &waiter)));
            let waited = held.somebody_waits();
            token.cancel(CancelReason::User);
            let second = answered.recv_timeout(LONG);
            let _ = held.release.send(());
            (waited, second, first.join())
        });
        assert!(waited, "the second caller waits");
        let cancelled = matches!(second, Ok(Err(RtError::Cancelled(CancelReason::User))));
        assert!(
            cancelled,
            "the second caller is cancelled while the shell runs"
        );
        let first = first.expect("no panic");
        assert!(
            first.is_ok_and(|answer| answer.is_some()),
            "the first caller is not"
        );
        assert_eq!(held.starts.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_cancelled_capture_is_not_kept() {
        let token = CancelToken::new();
        let starts = Arc::new(AtomicUsize::new(0));
        let (count, stop) = (Arc::clone(&starts), token.clone());
        let cache = LoginShellEnvCache::new(Arc::new(Scripted(move || {
            count.fetch_add(1, Ordering::SeqCst);
            stop.cancel(CancelReason::User);
            Ok(clean(good()))
        })));
        let first = cache.capture(&BTreeMap::new(), &token);
        assert!(matches!(first, Err(RtError::Cancelled(_))), "the first");
        for name in ["second", "third"] {
            let answer = cache.capture(&BTreeMap::new(), &CancelToken::new());
            assert!(answer.is_ok_and(|answer| answer.is_some()), "the {name}");
        }
        assert_eq!(
            starts.load(Ordering::SeqCst),
            2,
            "the third takes the kept one"
        );
    }

    #[test]
    fn a_panic_gives_the_turn_back() {
        let starts = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&starts);
        let cache = LoginShellEnvCache::new(Arc::new(Scripted(move || {
            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("a planned panic of the double");
            }
            Ok(clean(good()))
        })));
        let ask = |token: &CancelToken| cache.capture(&BTreeMap::new(), token);
        let first = catch_unwind(AssertUnwindSafe(|| ask(&CancelToken::new())));
        assert!(first.is_err(), "the panic reaches its caller");
        assert!(!cache.shared.lock().running, "nobody holds the turn");
        let second = ask(&CancelToken::new());
        assert!(second.is_ok_and(|answer| answer.is_some()), "the second");
    }

    #[test]
    fn the_first_answer_is_kept_as_the_rows_say() {
        let mut wrong = Vec::new();
        for row in rows("sync", 4) {
            let calls = row["calls"].as_array().expect("calls");
            let present = match &calls[0]["present"] {
                Value::Null => vec!["/invented/bash".to_string()],
                present => texts(present),
            };
            let ends = calls.iter().map(|call| match call["output"].as_str() {
                Some(output) => Ok(clean(output)),
                None => Err(RtError::Io(io::ErrorKind::NotFound.into())),
            });
            let double = Arc::new(Double {
                present,
                ..Double::with(ends)
            });
            let cache = LoginShellEnvCache::new(double.clone());
            let base_env = [("SHELL", "/invented/bash"), ("INVENTED_KEY", "v")]
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .into();
            let answered = row["answers"]
                .as_array()
                .expect("answers")
                .iter()
                .all(|expected| {
                    let answer = cache.capture(&base_env, &CancelToken::new());
                    answer.is_ok_and(|answer| answer == answer_of(expected))
                });
            let starts = double.starts.lock().expect("a lock");
            let expected = row["starts"].as_array().expect("starts");
            let as_expected = starts.len() == expected.len()
                && starts.iter().zip(expected).all(|(start, expected)| {
                    let options = &expected["options"];
                    expected["program"] == start.program
                        && texts(&expected["args"]) == start.args
                        && env_of(&options["env"]) == start.env
                        && options["timeout"] == start.timeout.as_millis() as u64
                        && options["maxBuffer"] == start.max_output_bytes
                });
            // Only the first call looks for a shell: one question, or four when none is there.
            let questions = if calls[0]["present"].is_null() { 1 } else { 4 };
            let asked_once = double.asked.lock().expect("a lock").len() == questions;
            if !answered || !as_expected || !asked_once {
                wrong.push(text(&row["case"]));
            }
        }
        assert!(wrong.is_empty(), "wrong for {wrong:?}");
    }

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = include_str!("../../../../lanes/t26/login_shell_env_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "the rows of the kind {kind}");
        rows
    }

    fn text(value: &Value) -> String {
        value.as_str().expect("a text").to_string()
    }

    fn texts(value: &Value) -> Vec<String> {
        value.as_array().expect("a list").iter().map(text).collect()
    }

    fn env_of(value: &Value) -> BTreeMap<String, String> {
        let members = value.as_object().expect("an environment");
        members
            .iter()
            .map(|(name, value)| (name.clone(), text(value)))
            .collect()
    }

    /// The answer of a row: a list of names and values, or null.
    fn answer_of(value: &Value) -> Option<LoginShellEnvSnapshot> {
        let variables = value
            .as_array()?
            .iter()
            .map(|pair| (text(&pair[0]), text(&pair[1])))
            .collect();
        Some(LoginShellEnvSnapshot { variables })
    }

    fn good() -> String {
        format!("{START}INVENTED_ONE=1\0{END}")
    }

    fn clean(output: impl Into<Vec<u8>>) -> LoginShellEnd {
        LoginShellEnd {
            status: Some(0),
            signal: None,
            timed_out: false,
            truncated: false,
            stdout: output.into(),
            stderr_bytes: 0,
        }
    }

    /// Plays the ends it was given, one for each start, and keeps what it was asked.
    #[derive(Default)]
    struct Double {
        present: Vec<String>,
        ends: Mutex<VecDeque<RtResult<LoginShellEnd>>>,
        asked: Mutex<Vec<String>>,
        starts: Mutex<Vec<LoginShellStart>>,
    }

    impl Double {
        fn with(ends: impl IntoIterator<Item = RtResult<LoginShellEnd>>) -> Double {
            Double {
                ends: Mutex::new(ends.into_iter().collect()),
                ..Double::default()
            }
        }
    }

    impl LoginShellExecutor for Double {
        fn is_executable(&self, path: &str) -> bool {
            self.asked.lock().expect("a lock").push(path.to_string());
            self.present.iter().any(|present| present == path)
        }

        fn execute(&self, start: &LoginShellStart, _: &CancelToken) -> RtResult<LoginShellEnd> {
            self.starts.lock().expect("a lock").push(start.clone());
            let next = self.ends.lock().expect("a lock").pop_front();
            next.unwrap_or(Err(RtError::Closed))
        }
    }

    /// The answer for a shell that is handed in and ends as told.
    fn answer_to(ended: RtResult<LoginShellEnd>) -> Option<LoginShellEnvSnapshot> {
        let options = LoginShellCapture {
            base_env: &BTreeMap::new(),
            platform: "linux",
            shell: LoginShellChoice::At("/invented/sh"),
            timeout: DEFAULT_LOGIN_SHELL_TIMEOUT,
        };
        let double = Double::with([ended]);
        capture_login_shell_env_snapshot(&options, &double, &CancelToken::new())
            .unwrap_or_else(|_| panic!("nobody cancelled"))
    }

    #[test]
    fn the_systems_directories_stand_in_front_of_path() {
        for row in rows("bootstrap", 6) {
            for platform in ["linux", "darwin"] {
                let path = bootstrap_path(platform, row["current"].as_str());
                assert_eq!(row[platform], path, "{platform}: {}", row["current"]);
            }
        }
    }

    #[test]
    fn a_shell_is_started_as_the_rows_say() {
        let mut wrong = Vec::new();
        let mut see = |name: &str, row: &Value, env: &Value, shell: &Value, limit: &Value| {
            let base_env = env_of(env);
            let path = shell.as_str();
            let millis = limit.as_u64().unwrap_or(4_000);
            let options = LoginShellCapture {
                base_env: &base_env,
                platform: row["options"]["platform"].as_str().unwrap_or("linux"),
                shell: path.map_or(LoginShellChoice::Nobody, LoginShellChoice::At),
                timeout: Duration::from_millis(millis),
            };
            let double = Double::with([Ok(clean(good()))]);
            let answer = capture_login_shell_env_snapshot(&options, &double, &CancelToken::new());
            let starts = double.starts.lock().expect("a lock");
            let expected = &row["start"];
            let as_expected = match starts.as_slice() {
                [] => expected.is_null(),
                [start] => {
                    !expected.is_null()
                        && expected["program"] == start.program
                        && texts(&expected["args"]) == start.args
                        && env_of(&expected["options"]["env"]) == start.env
                        && row["timer"] == millis
                        && start.timeout == Duration::from_millis(millis)
                        && start.max_output_bytes == 2_097_152
                }
                _ => false,
            };
            let answered = answer.is_ok_and(|answer| answer == answer_of(&row["answer"]));
            if !as_expected || !answered || !double.asked.lock().expect("a lock").is_empty() {
                wrong.push(name.to_string());
            }
        };
        for row in rows("start", 8) {
            let name = text(&row["shellPath"]);
            see(
                &name,
                &row,
                &row["baseEnv"],
                &row["shellPath"],
                &Value::Null,
            );
        }
        for row in rows("options", 7) {
            let options = &row["options"];
            let (env, shell) = (&options["baseEnv"], &options["shellPath"]);
            see(&text(&row["case"]), &row, env, shell, &options["timeoutMs"]);
        }
        assert!(wrong.is_empty(), "wrong for {wrong:?}");
    }

    #[test]
    fn the_first_shell_that_may_be_executed_is_taken() {
        for row in rows("choice", 5) {
            let shell = row["SHELL"].as_str();
            let base_env = shell
                .map(|shell| ("SHELL".to_string(), shell.to_string()))
                .into_iter()
                .collect();
            let options = LoginShellCapture {
                base_env: &base_env,
                platform: "linux",
                shell: LoginShellChoice::ByRule,
                timeout: DEFAULT_LOGIN_SHELL_TIMEOUT,
            };
            let double = Double {
                present: texts(&row["present"]),
                ..Double::with([Ok(clean(good()))])
            };
            let answer = capture_login_shell_env_snapshot(&options, &double, &CancelToken::new());
            let case = format!("{} of {}", row["SHELL"], row["present"]);
            assert_eq!(
                *double.asked.lock().expect("a lock"),
                texts(&row["asked"]),
                "{case}"
            );
            let starts = double.starts.lock().expect("a lock");
            let program = starts.first().map(|start| start.program.as_str());
            assert_eq!(program, row["program"].as_str(), "{case}");
            let flag = starts.first().map(|start| start.args[0].as_str());
            assert_eq!(flag, row["args"].as_str(), "{case}");
            let answered = answer.is_ok_and(|answer| answer == answer_of(&row["answer"]));
            assert!(answered, "the answer for {case}");
        }
    }

    #[test]
    fn the_environment_is_cut_out_of_the_output() {
        let mut wrong = Vec::new();
        for row in rows("cut", 24) {
            if answer_to(Ok(clean(text(&row["output"])))) != answer_of(&row["answer"]) {
                wrong.push(text(&row["case"]));
            }
        }
        for row in rows("bytes", 4) {
            let digits = texts(&row["chunks"]).concat();
            let output: Vec<u8> = (0..digits.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).expect("a byte"))
                .collect();
            let case = text(&row["case"]);
            let mut expected = answer_of(&row["answer"]);
            if case == "character-cut" {
                // The recorded deviation: the original damages the character, the port does not.
                let snapshot = expected.as_mut().expect("the original's answer");
                let value = snapshot
                    .variables
                    .insert("INVENTED_ONE".into(), "\u{e9}".into());
                assert!(
                    value.as_deref() == Some("\u{fffd}\u{fffd}"),
                    "the row {case}"
                );
            }
            if answer_to(Ok(clean(output))) != expected {
                wrong.push(case);
            }
        }
        assert!(wrong.is_empty(), "wrong for {wrong:?}");
    }

    /// What an executor tells of a shell that did what the steps of a row say.
    fn end_of(steps: &[Value]) -> RtResult<LoginShellEnd> {
        let mut end = clean("");
        for step in steps {
            match step[0].as_str().expect("a step") {
                "out" => end.stdout.extend(text(&step[1]).bytes()),
                "err" => end.stderr_bytes += text(&step[1]).len(),
                "fill" => {
                    let bytes = step[2].as_u64().expect("a count") as usize;
                    if step[1] == "out" {
                        end.stdout.resize(end.stdout.len() + bytes, b'x');
                    } else {
                        end.stderr_bytes += bytes;
                    }
                }
                "close" => {
                    end.status = step[1].as_i64().map(|status| status as i32);
                    end.signal = step[2].as_str().map(|_| 15);
                }
                "error" => return Err(RtError::Io(io::ErrorKind::NotFound.into())),
                "deadline" => {
                    end.timed_out = true;
                    (end.status, end.signal) = (None, Some(9));
                }
                "group-is-gone" => {}
                other => panic!("no step {other}"),
            }
        }
        Ok(end)
    }

    #[test]
    fn a_shell_that_did_not_end_well_gives_no_snapshot() {
        let mut wrong = Vec::new();
        for row in rows("end", 12) {
            let steps = row["steps"].as_array().expect("steps");
            if answer_to(end_of(steps)) != answer_of(&row["answer"]) {
                wrong.push(text(&row["case"]));
            }
        }
        let mut dropped = clean(good());
        dropped.truncated = true;
        if answer_to(Ok(dropped)).is_some() {
            wrong.push("an executor that dropped output".to_string());
        }
        let mut late = clean(good());
        late.timed_out = true;
        if answer_to(Ok(late)).is_some() {
            wrong.push("a limit that came behind the exit".to_string());
        }
        assert!(wrong.is_empty(), "wrong for {wrong:?}");
    }

    #[test]
    fn a_failure_tells_nothing_of_what_the_shell_wrote() {
        let mark = "INVENTED_MARK_7431";
        let start = LoginShellStart {
            program: "/invented/sh".to_string(),
            args: vec![mark.to_string()],
            env: BTreeMap::from([(mark.to_string(), mark.to_string())]),
            timeout: Duration::from_millis(25),
            max_output_bytes: 64,
        };
        let ended = |change: fn(&mut LoginShellEnd)| {
            let mut end = clean(mark);
            change(&mut end);
            Ok(end)
        };
        let cases = [
            (
                Err(RtError::Io(io::Error::other(mark))),
                "could not start: other error",
            ),
            (
                Err(RtError::Other(mark.to_string())),
                "could not start: other error",
            ),
            (ended(|end| end.timed_out = true), "timed out after 25ms"),
            (ended(|end| end.stderr_bytes = 64), "exceeded 64 bytes"),
            (
                ended(|end| end.status = Some(3)),
                "exited with code 3, signal none",
            ),
            (
                ended(|end| (end.status, end.signal) = (None, Some(15))),
                "exited with code null, signal 15",
            ),
        ];
        for (end, expected) in cases {
            let Err(failure) = read_end(end, &start) else {
                panic!("no failure: {expected}");
            };
            let told = failure.to_string();
            let whole = format!("login shell environment capture {expected}");
            assert!(told == whole, "the text of: {expected}");
            let silent = !told.contains(mark) && !format!("{failure:?}").contains(mark);
            assert!(silent, "the mark stands in: {expected}");
        }
    }
}
