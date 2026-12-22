//! Port of `apps/zcode-cli/packages/cli/src/shutdown.ts` (141 lines): the end of a CLI process,
//! by a signal or by the watchdog.
//!
//! Differences from the TypeScript:
//! - The signals arrive on a named thread ([`CliShutdownProcess::next_signal`]) instead of node's
//!   event loop. [`CliShutdownHandlers::unregister`] ends that thread; when a shutdown is already
//!   running it waits for it, so the exit status of the signal (130 for SIGINT) wins over the
//!   status of the interrupted command, as it does in the original.
//! - `flushE2ECoverage` writes V8 coverage and has no counterpart here.

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use zc_rt::CancelToken;
use zc_rt::registry::{Handle, Registry};
use zc_rt::signal::{SignalPipe, signal_name};

const DEFAULT_SHUTDOWN_CLEANUP_TIMEOUT_MS: i64 = 2_000;
/// `DEFAULT_CLI_CLEANUP_TIMEOUT_MS`.
pub const DEFAULT_CLI_CLEANUP_TIMEOUT_MS: i64 = 6_000;
const DEFAULT_CLI_EXIT_WATCHDOG_TIMEOUT_MS: i64 = 1_000;
/// How often the signal thread looks at its pipe.
const SIGNAL_POLL: Duration = Duration::from_millis(20);

/// `exitProcess(code)`.
pub type ExitProcess = Arc<dyn Fn(i32) + Send + Sync>;
/// `abort(signal)`.
pub type AbortOnSignal = Box<dyn Fn(&str) + Send>;
/// `cleanup()`.
pub type CliCleanup = Arc<dyn Fn() + Send + Sync>;

/// `CliShutdownProcess`: where the shutdown signals come from.
pub trait CliShutdownProcess: Send {
    /// Waits for the next signal (`"SIGINT"`, ...); `None` once `stop` is cancelled.
    fn next_signal(&mut self, stop: &CancelToken) -> Option<String>;
}

/// The signals of this process.
struct ProcessSignals(SignalPipe);

impl CliShutdownProcess for ProcessSignals {
    fn next_signal(&mut self, stop: &CancelToken) -> Option<String> {
        loop {
            if let Some(signo) = self.0.drain().first() {
                return Some(signal_name(*signo).unwrap_or("SIGTERM").to_string());
            }
            if stop.wait(SIGNAL_POLL) {
                return None;
            }
        }
    }
}

fn shutdown_signals() -> Vec<i32> {
    #[cfg(unix)]
    return vec![libc::SIGINT, libc::SIGTERM, libc::SIGHUP];
    #[cfg(not(unix))]
    vec![libc::SIGINT, libc::SIGTERM]
}

/// `CliShutdownOptions`.
pub struct CliShutdownOptions {
    /// `abort(signal)`.
    pub abort: Option<AbortOnSignal>,
    /// `cleanup`.
    pub cleanup: CliCleanup,
    /// `cleanupTimeoutMs`.
    pub cleanup_timeout_ms: Option<i64>,
    /// `exitProcess`: ends this process when absent.
    pub exit_process: Option<ExitProcess>,
    /// `process`: the signals of this process when absent.
    pub process: Option<Box<dyn CliShutdownProcess>>,
}

/// What `registerCliShutdownHandlers` returns.
pub struct CliShutdownHandlers {
    stop: CancelToken,
    thread: Option<Handle<()>>,
}

impl CliShutdownHandlers {
    /// The returned `unregister()`.
    pub fn unregister(self) {
        self.stop.cancel(zc_rt::CancelReason::Shutdown);
        if let Some(thread) = self.thread {
            let _ = thread.join();
        }
    }
}

fn exit_process_or_default(exit_process: Option<ExitProcess>) -> ExitProcess {
    exit_process.unwrap_or_else(|| Arc::new(|code| std::process::exit(code)))
}

/// `registerCliShutdownHandlers(options)`: the first signal aborts the work, runs the cleanup
/// (bounded) and ends the process. Shell children run in process groups of their own, so the
/// application must be closed explicitly before the process ends.
pub fn register_cli_shutdown_handlers(options: CliShutdownOptions) -> CliShutdownHandlers {
    let stop = CancelToken::new();
    let source = options.process.or_else(|| {
        SignalPipe::install(&shutdown_signals())
            .ok()
            .map(|pipe| Box::new(ProcessSignals(pipe)) as Box<dyn CliShutdownProcess>)
    });
    let exit_process = exit_process_or_default(options.exit_process);
    let timeout_ms = options
        .cleanup_timeout_ms
        .unwrap_or(DEFAULT_SHUTDOWN_CLEANUP_TIMEOUT_MS)
        .max(0);
    let thread = source.and_then(|mut source| {
        let stop = stop.clone();
        Registry::global()
            .try_spawn("cli-shutdown", move || {
                let Some(signal) = source.next_signal(&stop) else {
                    return;
                };
                if let Some(abort) = &options.abort {
                    abort(&signal);
                }
                let cleanup = options.cleanup.clone();
                run_cli_cleanup_with_timeout(move || cleanup(), timeout_ms);
                exit_process(exit_code_for_signal(&signal));
            })
            .ok()
    });
    CliShutdownHandlers { stop, thread }
}

fn exit_code_for_signal(signal: &str) -> i32 {
    match signal {
        "SIGHUP" => 129,
        "SIGINT" => 130,
        "SIGTERM" => 143,
        _ => 1,
    }
}

/// `runCliCleanupWithTimeout(cleanup, timeoutMs)`: waits for the cleanup at most `timeout_ms`
/// (0: without a limit). The cleanup is best effort: its failure does not stop the exit.
pub fn run_cli_cleanup_with_timeout(cleanup: impl FnOnce() + Send + 'static, timeout_ms: i64) {
    let (done, finished) = mpsc::channel::<()>();
    let spawned = Registry::global().try_spawn("cli-cleanup", move || {
        // Dropped when the cleanup returns or panics: both end the wait.
        let _done = done;
        cleanup();
    });
    let Ok(thread) = spawned else {
        return;
    };
    if timeout_ms == 0 {
        let _ = thread.join();
    } else {
        let _ = finished.recv_timeout(Duration::from_millis(timeout_ms.unsigned_abs()));
    }
}

/// `CliExitWatchdogOptions`.
pub struct CliExitWatchdogOptions {
    /// `exitCode`.
    pub exit_code: i32,
    /// `exitProcess`: ends this process when absent.
    pub exit_process: Option<ExitProcess>,
    /// `timeoutMs`.
    pub timeout_ms: Option<i64>,
}

/// `scheduleCliExitWatchdog(options)`: ends the process when something still holds it after the
/// deadline; a natural end is not delayed. The returned function takes it back.
pub fn schedule_cli_exit_watchdog(options: CliExitWatchdogOptions) -> impl FnOnce() {
    let cancelled = CancelToken::new();
    let token = cancelled.clone();
    let timeout_ms = options
        .timeout_ms
        .unwrap_or(DEFAULT_CLI_EXIT_WATCHDOG_TIMEOUT_MS)
        .max(1);
    let exit_process = exit_process_or_default(options.exit_process);
    let thread = Registry::global().try_spawn("cli-exit-watchdog", move || {
        if !token.wait(Duration::from_millis(timeout_ms.unsigned_abs())) {
            exit_process(options.exit_code);
        }
    });
    move || {
        cancelled.cancel(zc_rt::CancelReason::Shutdown);
        if let Ok(thread) = thread {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use super::*;

    /// Gives one signal, or none until the stop.
    struct Fake(Option<&'static str>);

    impl CliShutdownProcess for Fake {
        fn next_signal(&mut self, stop: &CancelToken) -> Option<String> {
            match self.0.take() {
                Some(signal) => Some(signal.to_string()),
                None => {
                    while !stop.wait(Duration::from_secs(1)) {}
                    None
                }
            }
        }
    }

    fn run(signal: Option<&'static str>) -> Vec<String> {
        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        let push = |log: &Arc<Mutex<Vec<String>>>| {
            let log = log.clone();
            move |line: String| log.lock().unwrap().push(line)
        };
        let (abort, cleanup, exit) = (push(&log), push(&log), push(&log));
        let handlers = register_cli_shutdown_handlers(CliShutdownOptions {
            abort: Some(Box::new(move |signal| abort(format!("abort {signal}")))),
            cleanup: Arc::new(move || cleanup("cleanup".to_string())),
            cleanup_timeout_ms: Some(1_000),
            exit_process: Some(Arc::new(move |code| exit(format!("exit {code}")))),
            process: Some(Box::new(Fake(signal))),
        });
        if signal.is_some() {
            while !log
                .lock()
                .unwrap()
                .iter()
                .any(|line| line.starts_with("exit"))
            {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        handlers.unregister();
        std::mem::take(&mut *log.lock().unwrap())
    }

    /// Expected values read from the source, not probed.
    #[test]
    fn a_signal_aborts_cleans_up_and_exits_with_its_status() {
        for (signal, code) in [("SIGINT", 130), ("SIGTERM", 143), ("SIGHUP", 129)] {
            assert_eq!(
                run(Some(signal)),
                [
                    format!("abort {signal}"),
                    "cleanup".to_string(),
                    format!("exit {code}")
                ]
            );
        }
        assert!(run(None).is_empty());
    }

    #[test]
    fn a_cleanup_that_hangs_or_panics_does_not_hold_the_exit() {
        let started = Instant::now();
        let release = CancelToken::new();
        let held = release.clone();
        run_cli_cleanup_with_timeout(
            move || {
                held.wait(Duration::from_secs(30));
            },
            20,
        );
        assert!(started.elapsed() < Duration::from_secs(10));
        release.cancel(zc_rt::CancelReason::Shutdown);
        run_cli_cleanup_with_timeout(|| std::panic::resume_unwind(Box::new("cleanup")), 60_000);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn the_watchdog_fires_after_its_deadline_unless_taken_back() {
        let codes = Arc::new(Mutex::new(Vec::new()));
        let schedule = |timeout_ms: i64| {
            let codes = codes.clone();
            schedule_cli_exit_watchdog(CliExitWatchdogOptions {
                exit_code: 3,
                exit_process: Some(Arc::new(move |code| codes.lock().unwrap().push(code))),
                timeout_ms: Some(timeout_ms),
            })
        };
        schedule(60_000)();
        assert!(codes.lock().unwrap().is_empty());
        let take_back = schedule(1);
        while codes.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
        take_back();
        assert_eq!(*codes.lock().unwrap(), [3]);
    }
}
