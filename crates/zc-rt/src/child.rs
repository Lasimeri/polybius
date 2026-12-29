//! Child processes: the port's replacement for `node:child_process` as the execution adapters
//! use it (`spawn` with `detached: true`, piped stdio, process-tree termination, output caps).
//!
//! Ports the process handling of `adapters/src/exec/node-execution-adapter-run.ts` and
//! `process-tree.ts`; it is the only way the port starts a child (PORTING.md, section 5).
//!
//! * [`run_child`] runs a command to completion. Both output pipes are drained on their own
//!   threads, output beyond [`ChildSpec::max_output_bytes`] is dropped and flagged, a timeout or
//!   a cancelled token kills the whole process tree (`SIGTERM`, then `SIGKILL` after 2 s) and the
//!   output captured so far is still returned.
//! * [`spawn_child`] starts a long-lived child and reports it as a stream of [`ChildEvent`]s. It can
//!   have more pipes than the three standard streams ([`ChildSpec::extra_pipe`]). No descriptor is
//!   moved onto a fixed number: the child's end keeps the number it was made with, and the child
//!   reads that number from its environment.
//!
//! Differences from the TypeScript code: the SIGTERM to SIGKILL delay is 2 s for every kill (the
//! TypeScript code uses 750 ms for generic children and 1.5 s for bash); bash's "write the output
//! to a file" mode is not here (callers redirect in the shell command); a child that cannot be
//! reaped 5 s after `SIGKILL` is reported with `signal: Some(SIGKILL)` and left to its reaper
//! thread (the TypeScript code does the same with `finishExit`). Unix only (Linux and macOS);
//! Windows is out of scope for the port for now.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use libc::c_int;

use crate::cancel::CancelToken;
use crate::clock::Clock;
use crate::error::{RtError, RtResult};
use crate::mailbox::{Mailbox, Sender, mailbox};
use crate::poll::{Interest, Waker, pipe_cloexec, poll_fds, set_nonblocking};
use crate::registry::{Handle, Registry};

/// Default for [`ChildSpec::max_output_bytes`]: 10 MiB per stream (`DEFAULT_INLINE_OUTPUT_BYTES`
/// of the TypeScript adapters).
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 10 * 1024 * 1024;

/// The program and the directory print as they are; the arguments, the values of the environment
/// and the input are named by their lengths, because each can hold a secret.
impl std::fmt::Debug for ChildSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        struct Length(usize);
        impl std::fmt::Debug for Length {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{} bytes", self.0)
            }
        }
        struct Arguments<'a>(&'a [String]);
        impl std::fmt::Debug for Arguments<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{} ", self.0.len())?;
                let lengths = self.0.iter().map(|argument| Length(argument.len()));
                f.debug_list().entries(lengths).finish()
            }
        }
        struct Named<'a>(&'a [(String, String)]);
        impl std::fmt::Debug for Named<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let entries = self.0.iter();
                let lengths = entries.map(|(name, value)| (name, Length(value.len())));
                f.debug_map().entries(lengths).finish()
            }
        }
        let input = self.stdin.as_ref().map(|input| Length(input.len()));
        let stdin: &dyn std::fmt::Debug = match &input {
            Some(length) => length,
            None => &"absent",
        };
        f.debug_struct("ChildSpec")
            .field("program", &self.program)
            .field("args", &Arguments(&self.args))
            .field("cwd", &self.cwd)
            .field("env", &Named(&self.env))
            .field("clear_env", &self.clear_env)
            .field("stdin", stdin)
            .field("new_process_group", &self.new_process_group)
            .field("max_output_bytes", &self.max_output_bytes)
            .field("extra_pipes", &self.extra_pipes)
            .finish()
    }
}

/// How a child is started.
#[derive(Clone, PartialEq, Eq)]
pub struct ChildSpec {
    /// The program, looked up in `PATH` unless it contains a slash.
    pub program: String,
    /// The arguments, without the program name.
    pub args: Vec<String>,
    /// The working directory; `None` inherits the parent's.
    pub cwd: Option<PathBuf>,
    /// Environment variables set on top of the inherited ones (or of nothing, with `clear_env`).
    pub env: Vec<(String, String)>,
    /// Start from an empty environment instead of the parent's.
    pub clear_env: bool,
    /// Bytes written to the child's standard input, which is then closed. In [`run_child`],
    /// `None` connects standard input to the null device (`stdio: "ignore"` in the TypeScript
    /// code). In [`spawn_child`], `None` leaves a pipe open for [`RunningChild::stdin`].
    pub stdin: Option<Vec<u8>>,
    /// Run the child as the leader of a new session and process group (`detached: true` in
    /// Node). The whole tree can then be signalled through the group, and the child has no
    /// controlling terminal, so it cannot read from or draw on the user's terminal.
    pub new_process_group: bool,
    /// Capture limit per stream in [`run_child`]: stdout and stderr each keep at most this many
    /// bytes, the rest is read and dropped so that the child never blocks on a full pipe.
    /// [`spawn_child`] streams everything and ignores it.
    pub max_output_bytes: usize,
    /// Pipes beside the three standard streams, each with the name of the environment variable in
    /// which the child finds the number of its end; see [`ChildSpec::extra_pipe`].
    pub extra_pipes: Vec<(String, PipeDirection)>,
}

/// Who writes into an extra pipe of a child.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeDirection {
    /// The child writes, the parent reads.
    ChildWrites,
    /// The parent writes, the child reads.
    ChildReads,
}

impl Default for ChildSpec {
    fn default() -> Self {
        ChildSpec {
            program: String::new(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            clear_env: false,
            stdin: None,
            new_process_group: true,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            extra_pipes: Vec::new(),
        }
    }
}

impl ChildSpec {
    /// A spec for `program` with no arguments, a new process group and the default output cap.
    pub fn new(program: impl Into<String>) -> ChildSpec {
        ChildSpec {
            program: program.into(),
            ..ChildSpec::default()
        }
    }

    /// A spec that runs `script` with `sh -c`.
    pub fn shell(script: impl Into<String>) -> ChildSpec {
        ChildSpec::new("sh").arg("-c").arg(script)
    }

    /// Appends one argument.
    pub fn arg(mut self, arg: impl Into<String>) -> ChildSpec {
        self.args.push(arg.into());
        self
    }

    /// Appends several arguments.
    pub fn args<I, S>(mut self, args: I) -> ChildSpec
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// Sets the working directory.
    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> ChildSpec {
        self.cwd = Some(dir.into());
        self
    }

    /// Sets one environment variable.
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> ChildSpec {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Starts from an empty environment.
    pub fn clear_env(mut self) -> ChildSpec {
        self.clear_env = true;
        self
    }

    /// Sets the bytes written to standard input.
    pub fn stdin_bytes(mut self, data: impl Into<Vec<u8>>) -> ChildSpec {
        self.stdin = Some(data.into());
        self
    }

    /// Chooses whether the child leads a new session and process group.
    pub fn process_group(mut self, on: bool) -> ChildSpec {
        self.new_process_group = on;
        self
    }

    /// Sets the per-stream capture limit of [`run_child`].
    pub fn max_output(mut self, bytes: usize) -> ChildSpec {
        self.max_output_bytes = bytes;
        self
    }

    /// Gives a child of [`spawn_child`] one more pipe. The child finds the number of its end in the
    /// environment variable `env_name`; the parent takes the other end with
    /// [`RunningChild::take_pipe`]. Both ends block.
    ///
    /// Starting the child fails with `InvalidInput` when the name is empty, holds `=` or NUL, stands
    /// twice, or is also set by [`ChildSpec::env`].
    pub fn extra_pipe(
        mut self,
        env_name: impl Into<String>,
        direction: PipeDirection,
    ) -> ChildSpec {
        self.extra_pipes.push((env_name.into(), direction));
        self
    }
}

/// Both streams are named by their lengths, because a child can print a secret.
impl std::fmt::Debug for ChildOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChildOutput")
            .field("status", &self.status)
            .field("signal", &self.signal)
            .field("stdout", &format_args!("{} bytes", self.stdout.len()))
            .field("stderr", &format_args!("{} bytes", self.stderr.len()))
            .field("truncated", &self.truncated)
            .field("timed_out", &self.timed_out)
            .finish()
    }
}

/// What [`run_child`] returns.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct ChildOutput {
    /// The exit code, when the child exited by itself.
    pub status: Option<i32>,
    /// The signal that terminated the child, when it died by one. A child that could not be
    /// reaped within 5 s after `SIGKILL` is reported as `Some(SIGKILL)`.
    pub signal: Option<i32>,
    /// What the child wrote to standard output (at most `max_output_bytes`).
    pub stdout: Vec<u8>,
    /// What the child wrote to standard error (at most `max_output_bytes`).
    pub stderr: Vec<u8>,
    /// True when either stream produced more than `max_output_bytes`.
    pub truncated: bool,
    /// True when the timeout was what stopped the child (the first stop request wins).
    pub timed_out: bool,
}

impl ChildOutput {
    /// True when the child exited with code 0 and was not stopped by the timeout.
    pub fn success(&self) -> bool {
        self.status == Some(0) && !self.timed_out
    }

    /// Standard output as text, invalid UTF-8 replaced.
    pub fn stdout_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// Standard error as text, invalid UTF-8 replaced.
    pub fn stderr_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// How a child ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildExit {
    /// The exit code, when the child exited by itself.
    pub status: Option<i32>,
    /// The terminating signal, when the child died by one.
    pub signal: Option<i32>,
}

impl From<ExitStatus> for ChildExit {
    fn from(status: ExitStatus) -> Self {
        ChildExit {
            status: status.code(),
            signal: status.signal(),
        }
    }
}

/// A chunk is named by its length, because a child can print a secret.
impl std::fmt::Debug for ChildEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut chunk = |name: &str, bytes: &[u8]| {
            f.debug_tuple(name)
                .field(&format_args!("{} bytes", bytes.len()))
                .finish()
        };
        match self {
            ChildEvent::Stdout(bytes) => chunk("Stdout", bytes),
            ChildEvent::Stderr(bytes) => chunk("Stderr", bytes),
            ChildEvent::Exit { status, signal } => f
                .debug_struct("Exit")
                .field("status", status)
                .field("signal", signal)
                .finish(),
        }
    }
}

/// One thing that happened to a [`RunningChild`].
#[derive(Clone, PartialEq, Eq)]
pub enum ChildEvent {
    /// A chunk read from the child's standard output.
    Stdout(Vec<u8>),
    /// A chunk read from the child's standard error.
    Stderr(Vec<u8>),
    /// The child exited. Posted after the last output chunk, once both pipes reached end of file
    /// or [`KillPolicy::io_drain`] after the exit when a descendant keeps a pipe open (output
    /// that arrives later is still delivered, after this event).
    Exit {
        /// The exit code, when the child exited by itself.
        status: Option<i32>,
        /// The terminating signal, when the child died by one.
        signal: Option<i32>,
    },
}

/// The timings of termination, in real time (they govern real processes, not logical time).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KillPolicy {
    /// Delay between `SIGTERM` and `SIGKILL` (2 s).
    pub term_to_kill: Duration,
    /// How long after the exit of the child its output pipes may stay open before the leftover
    /// process group is terminated and, failing that, the pipes are abandoned (1 s;
    /// `IO_DRAIN_TIMEOUT_MS` of the TypeScript adapters).
    pub io_drain: Duration,
    /// How long to wait for the exit of a child that received `SIGKILL` before reporting it
    /// killed anyway (5 s; `FORCE_EXIT_AFTER_KILL_MS`).
    pub force_exit_after_kill: Duration,
}

impl Default for KillPolicy {
    fn default() -> Self {
        KillPolicy {
            term_to_kill: Duration::from_secs(2),
            io_drain: Duration::from_secs(1),
            force_exit_after_kill: Duration::from_secs(5),
        }
    }
}

// ---- process trees ----

/// Sends `signo` to a process tree: the process group `root_pid` leads (or, failing that, the
/// process alone) and every descendant found in the process table right before signalling.
/// Port of `signalPosixProcessTree`; it covers workers that bash job control moved into other
/// process groups. `group_leader` says that `root_pid` leads its own process group. Roots with
/// a pid of 1 or less, and the caller's own process group, are never signalled. Failures
/// (the process is gone, not permitted) are ignored.
pub fn signal_process_tree(root_pid: i32, signo: c_int, group_leader: bool) {
    if root_pid <= 1 {
        return;
    }
    let own = i32::try_from(std::process::id()).unwrap_or(0);
    let descendants = collect_descendants(&process_table(), root_pid, own);
    // SAFETY: `getpgrp` takes no arguments and cannot fail.
    let own_group = unsafe { libc::getpgrp() };
    let mut reached = false;
    if group_leader && root_pid != own_group {
        reached = send_signal(-root_pid, signo);
    }
    if !reached {
        send_signal(root_pid, signo);
    }
    for pid in descendants {
        send_signal(pid, signo);
    }
}

fn send_signal(target: i32, signo: c_int) -> bool {
    // SAFETY: `kill` takes two integers; the callers pass a positive pid or a negated group id
    // other than 0 and 1, never 0, -1 or the caller's own group.
    unsafe { libc::kill(target, signo) == 0 }
}

/// True when some process of the group `group_id` exists (permission denied counts as existing).
fn group_alive(group_id: i32) -> bool {
    // SAFETY: signal 0 only checks that the target exists; `group_id` is a child's pid.
    if unsafe { libc::kill(-group_id, 0) } == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Every `(pid, parent pid)` pair of the machine.
#[cfg(target_os = "linux")]
fn process_table() -> Vec<(i32, i32)> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let pid: i32 = entry.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
            Some((pid, parent_from_stat(&stat)?))
        })
        .collect()
}

/// Every `(pid, parent pid)` pair of the machine, from `ps` where there is no `/proc`.
#[cfg(not(target_os = "linux"))]
fn process_table() -> Vec<(i32, i32)> {
    let listing = Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .current_dir("/")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match listing {
        Ok(output) => parse_ps_table(&String::from_utf8_lossy(&output.stdout)),
        Err(_) => Vec::new(),
    }
}

/// The parent pid in the text of `/proc/<pid>/stat`: `pid (comm) state ppid ...`, where `comm`
/// may itself contain spaces and parentheses, so the last `)` ends it.
#[cfg(any(target_os = "linux", test))]
fn parent_from_stat(stat: &str) -> Option<i32> {
    let after = &stat[stat.rfind(')')? + 1..];
    after.split_whitespace().nth(1)?.parse().ok()
}

/// Parses `ps -A -o pid= -o ppid=` output, skipping lines that are not two numbers.
#[cfg(any(not(target_os = "linux"), test))]
fn parse_ps_table(listing: &str) -> Vec<(i32, i32)> {
    listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let parent = fields.next()?.parse().ok()?;
            match fields.next() {
                None => Some((pid, parent)),
                Some(_) => None,
            }
        })
        .collect()
}

/// Breadth-first descendants of `root` in a process table, never `root`, pid 1 or below, or `own`.
fn collect_descendants(table: &[(i32, i32)], root: i32, own: i32) -> Vec<i32> {
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for &(pid, parent) in table {
        children.entry(parent).or_default().push(pid);
    }
    let mut found: Vec<i32> = Vec::new();
    let mut queue = std::collections::VecDeque::from([root]);
    while let Some(parent) = queue.pop_front() {
        for &pid in children.get(&parent).map(Vec::as_slice).unwrap_or_default() {
            if pid <= 1 || pid == root || pid == own || found.contains(&pid) {
                continue;
            }
            found.push(pid);
            queue.push_back(pid);
        }
    }
    found
}

/// A child's identity for signalling.
#[derive(Debug, Clone, Copy)]
struct Target {
    pid: i32,
    group: bool,
}

impl Target {
    /// Signals the tree. Once the leader has exited (and been reaped) its pid may be recycled, so
    /// then only its process group is addressed, and only when it led one.
    fn strike(&self, signo: c_int, leader_exited: bool) {
        if !leader_exited {
            signal_process_tree(self.pid, signo, self.group);
        } else if self.group {
            // SAFETY: `getpgrp` takes no arguments and cannot fail.
            if self.pid > 1 && self.pid != unsafe { libc::getpgrp() } {
                send_signal(-self.pid, signo);
            }
        }
    }

    /// True while something of the tree may still run.
    fn alive(&self, leader_exited: bool) -> bool {
        if self.group {
            group_alive(self.pid)
        } else {
            !leader_exited
        }
    }
}

// ---- starting a child ----

struct Launched {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: File,
    stderr: File,
    /// The parent's ends of the extra pipes, by the names of their variables.
    pipes: Vec<(String, File)>,
}

/// Refuses names of extra pipes that could not reach the child as they are.
fn check_extra_pipes(spec: &ChildSpec) -> io::Result<()> {
    let refused = |text: String| Err(io::Error::new(io::ErrorKind::InvalidInput, text));
    for (index, (name, _)) in spec.extra_pipes.iter().enumerate() {
        if name.is_empty() {
            return refused("the name of an extra pipe is empty".to_string());
        }
        if name.contains(['=', '\0']) {
            return refused(format!(
                "the name {name:?} of an extra pipe holds '=' or NUL"
            ));
        }
        if spec.extra_pipes[..index]
            .iter()
            .any(|(other, _)| other == name)
        {
            return refused(format!("two extra pipes have the name {name:?}"));
        }
        if spec.env.iter().any(|(key, _)| key == name) {
            return refused(format!(
                "the environment of the child sets the name {name:?} of an extra pipe"
            ));
        }
    }
    Ok(())
}

/// Makes one extra pipe: the parent's end, then the child's. Both are close-on-exec, so neither
/// leaks into a child that another thread starts meanwhile; the child's end keeps its number.
///
/// A child's end below 3 is refused (read, not probed): the standard library puts the child's
/// standard streams onto 0, 1 and 2 with its own `dup2` before our closure runs, which would
/// overwrite that end. By the coordinator's reading, not probed either, a Rust program opens the
/// null device on a standard descriptor that it finds closed at its start, so only a program that
/// closes one itself meets this.
fn make_extra_pipe(direction: PipeDirection) -> io::Result<(OwnedFd, OwnedFd)> {
    let (read, write) = pipe_cloexec().map_err(|err| match err {
        RtError::Io(err) => err,
        other => io::Error::other(other),
    })?;
    let (own_end, child_end) = match direction {
        PipeDirection::ChildWrites => (read, write),
        PipeDirection::ChildReads => (write, read),
    };
    if child_end.as_raw_fd() <= libc::STDERR_FILENO {
        return Err(io::Error::other(
            "an extra pipe got the number of a standard stream, one of which is closed",
        ));
    }
    Ok((own_end, child_end))
}

fn launch(spec: &ChildSpec, pipe_stdin: bool) -> io::Result<Launched> {
    if spec.program.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty program name",
        ));
    }
    check_extra_pipes(spec)?;
    let mut command = Command::new(&spec.program);
    command.args(&spec.args);
    if let Some(dir) = &spec.cwd {
        command.current_dir(dir);
    }
    if spec.clear_env {
        command.env_clear();
    }
    for (key, value) in &spec.env {
        command.env(key, value);
    }
    let mut pipes = Vec::new();
    let mut child_ends = Vec::new();
    for (name, direction) in &spec.extra_pipes {
        let (own_end, child_end) = make_extra_pipe(*direction)?;
        command.env(name, child_end.as_raw_fd().to_string());
        child_ends.push(child_end);
        pipes.push((name.clone(), File::from(own_end)));
    }
    command
        .stdin(if pipe_stdin {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let new_session = spec.new_process_group;
    if new_session || !child_ends.is_empty() {
        let numbers: Vec<c_int> = child_ends.iter().map(AsRawFd::as_raw_fd).collect();
        // SAFETY: the closure runs between fork and exec and calls only `setsid` and `fcntl`, which
        // are async-signal-safe; it allocates nothing and touches no lock, for the list of numbers
        // was built before the fork. `fcntl` clears the close-on-exec flag in the child alone.
        unsafe {
            command.pre_exec(move || {
                if new_session && libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                for number in &numbers {
                    if libc::fcntl(*number, libc::F_SETFD, 0) == -1 {
                        return Err(io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
    }
    let spawned = command.spawn();
    // The child has its own copies now. With these gone, a reader sees the end once the child is.
    drop(child_ends);
    let mut child = spawned?;
    let missing = || io::Error::other("the child's pipe is missing");
    let stdout = child.stdout.take().ok_or_else(missing);
    let stderr = child.stderr.take().ok_or_else(missing);
    match (stdout, stderr) {
        (Ok(stdout), Ok(stderr)) => Ok(Launched {
            stdin: child.stdin.take(),
            stdout: File::from(OwnedFd::from(stdout)),
            stderr: File::from(OwnedFd::from(stderr)),
            child,
            pipes,
        }),
        (Err(err), _) | (_, Err(err)) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(err)
        }
    }
}

/// Starts a helper thread through the process-wide thread registry (PORTING.md, section 5), so
/// that `registry::shutdown` joins it and `registry::live` names it while it runs.
fn spawn_named<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> io::Result<Handle<T>> {
    Registry::global()
        .try_spawn(name, work)
        .map_err(|err| match err {
            RtError::Io(err) => err,
            other => io::Error::other(other.to_string()),
        })
}

// ---- the helper threads ----

/// Reads `file` until end of file, handing every chunk to `sink` (which returns false to stop),
/// or until `waker` is woken.
fn pump(file: &File, waker: &Waker, mut sink: impl FnMut(&[u8]) -> bool) {
    let mut reader = file;
    let mut buffer = vec![0u8; 32 * 1024];
    let watched = [
        (file.as_raw_fd(), Interest::Read),
        (waker.fd(), Interest::Read),
    ];
    loop {
        match poll_fds(&watched, None) {
            Ok(ready)
                if ready
                    .iter()
                    .any(|entry| entry.index == 1 && entry.can_read()) =>
            {
                return;
            }
            Ok(_) => {}
            Err(_) => return,
        }
        match reader.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => {
                if !sink(&buffer[..count]) {
                    return;
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) => {}
            Err(_) => return,
        }
    }
}

/// Writes `data` to the child's standard input and closes it. A child that closes its input
/// early is not an error (the TypeScript code ignores `EPIPE` too). Stops when `waker` is woken.
fn feed_stdin(pipe: ChildStdin, data: &[u8], waker: &Waker) {
    let file = File::from(OwnedFd::from(pipe));
    if data.is_empty() {
        return;
    }
    let fd = file.as_raw_fd();
    let mut writer = &file;
    if set_nonblocking(fd, true).is_err() {
        let _ = writer.write_all(data);
        return;
    }
    let watched = [(fd, Interest::Write), (waker.fd(), Interest::Read)];
    let mut offset = 0;
    while offset < data.len() {
        match poll_fds(&watched, None) {
            Ok(ready)
                if ready
                    .iter()
                    .any(|entry| entry.index == 1 && entry.can_read()) =>
            {
                return;
            }
            Ok(_) => {}
            Err(_) => return,
        }
        match writer.write(&data[offset..]) {
            Ok(0) => return,
            Ok(count) => offset += count,
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) => {}
            Err(_) => return,
        }
    }
}

/// A capped copy of one output stream.
#[derive(Default)]
struct Captured {
    bytes: Vec<u8>,
    truncated: bool,
}

impl Captured {
    fn push(&mut self, chunk: &[u8], cap: usize) {
        let room = cap.saturating_sub(self.bytes.len());
        let take = room.min(chunk.len());
        self.bytes.extend_from_slice(&chunk[..take]);
        if take < chunk.len() {
            self.truncated = true;
        }
    }
}

// ---- supervision ----

/// Why a stop was requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopWhy {
    Cancelled,
    TimedOut,
    Killed,
}

/// Messages to the supervisor.
enum Ctl {
    Exited(ChildExit),
    ReaderDone,
    Stop(StopWhy),
    KillNow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrainMode {
    /// After the exit of the child, terminate what still holds its pipes (run_child).
    Terminate,
    /// After the exit of the child, report it and leave the pipes to their readers (spawn_child).
    Retain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Termed(Instant),
    Killed(Instant),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Term,
    Kill,
    GiveUp,
    Abandon,
    PostExit,
}

struct Verdict {
    exit: Option<ChildExit>,
    first_stop: Option<StopWhy>,
}

struct Supervision<'a> {
    ctl: &'a Mailbox<Ctl>,
    target: Target,
    policy: KillPolicy,
    readers: usize,
    drain: DrainMode,
    waker: &'a Waker,
}

/// What the supervisor does next if nothing arrives, and when.
fn next_due(
    exited: Option<Instant>,
    stage: Stage,
    policy: &KillPolicy,
    drain: DrainMode,
    group: bool,
) -> Option<(Instant, Step)> {
    match (exited, stage) {
        (None, Stage::Idle) => None,
        (None, Stage::Termed(at)) => Some((at + policy.term_to_kill, Step::Kill)),
        (None, Stage::Killed(at)) => Some((at + policy.force_exit_after_kill, Step::GiveUp)),
        (Some(at), Stage::Idle) => {
            let step = match drain {
                DrainMode::Retain => Step::PostExit,
                DrainMode::Terminate if group => Step::Term,
                DrainMode::Terminate => Step::Abandon,
            };
            Some((at + policy.io_drain, step))
        }
        (Some(_), Stage::Termed(at)) => Some((at + policy.term_to_kill, Step::Kill)),
        (Some(_), Stage::Killed(at)) => Some((at + policy.io_drain, Step::Abandon)),
    }
}

/// Runs the termination ladder until the child has exited and both readers are done, or the
/// ladder is exhausted. Wakes `waker` when it has to abandon the pipes.
fn supervise(job: &Supervision<'_>) -> Verdict {
    let never = CancelToken::new();
    let mut exit: Option<ChildExit> = None;
    let mut exited_at = Instant::now();
    let mut first_stop: Option<StopWhy> = None;
    let mut stage = Stage::Idle;
    let mut open = job.readers;
    loop {
        if exit.is_some() && open == 0 {
            break;
        }
        let exited = exit.map(|_| exited_at);
        let due = next_due(exited, stage, &job.policy, job.drain, job.target.group);
        let message = match due {
            None => match job.ctl.recv(&never) {
                Ok(message) => Some(message),
                Err(_) => break,
            },
            Some((at, _)) => {
                match job
                    .ctl
                    .recv_timeout(at.saturating_duration_since(Instant::now()), &never)
                {
                    Ok(message) => message,
                    Err(_) => break,
                }
            }
        };
        let leader_gone = exit.is_some();
        match message {
            Some(Ctl::Exited(status)) => {
                exit = Some(status);
                exited_at = Instant::now();
            }
            Some(Ctl::ReaderDone) => open = open.saturating_sub(1),
            Some(Ctl::Stop(why)) => {
                first_stop.get_or_insert(why);
                if stage == Stage::Idle {
                    job.target.strike(libc::SIGTERM, leader_gone);
                    stage = Stage::Termed(Instant::now());
                }
            }
            Some(Ctl::KillNow) => {
                first_stop.get_or_insert(StopWhy::Killed);
                if !matches!(stage, Stage::Killed(_)) {
                    job.target.strike(libc::SIGKILL, leader_gone);
                    stage = Stage::Killed(Instant::now());
                }
            }
            None => match due.map(|(_, step)| step) {
                Some(Step::Term) => {
                    job.target.strike(libc::SIGTERM, leader_gone);
                    stage = Stage::Termed(Instant::now());
                }
                Some(Step::Kill) => {
                    if job.target.alive(leader_gone) {
                        job.target.strike(libc::SIGKILL, leader_gone);
                    }
                    stage = Stage::Killed(Instant::now());
                }
                Some(Step::GiveUp | Step::Abandon) => {
                    job.waker.wake();
                    break;
                }
                Some(Step::PostExit) | None => break,
            },
        }
    }
    Verdict { exit, first_stop }
}

/// Shared exit state of a [`RunningChild`].
struct Shared {
    state: Mutex<SharedState>,
    changed: Condvar,
}

struct SharedState {
    exit: Option<ChildExit>,
    settled: bool,
}

impl Shared {
    fn new() -> Arc<Shared> {
        Arc::new(Shared {
            state: Mutex::new(SharedState {
                exit: None,
                settled: false,
            }),
            changed: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, SharedState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn record_exit(&self, exit: ChildExit) {
        self.lock().exit.get_or_insert(exit);
        self.changed.notify_all();
    }

    fn settle(&self) {
        self.lock().settled = true;
        self.changed.notify_all();
    }
}

/// Starts the thread that waits for the child and posts its exit.
fn start_waiter(
    mut child: Child,
    ctl: Sender<Ctl>,
    shared: Option<Arc<Shared>>,
) -> io::Result<Handle<()>> {
    spawn_named("zc-child-wait", move || {
        let exit = match child.wait() {
            Ok(status) => ChildExit::from(status),
            Err(_) => ChildExit {
                status: None,
                signal: None,
            },
        };
        if let Some(shared) = shared {
            shared.record_exit(exit);
        }
        let _ = ctl.send(Ctl::Exited(exit));
    })
}

// ---- run_child ----

/// Runs a child to completion and returns what it wrote.
///
/// * `cancel`: when it fires, the child's process tree is terminated (`SIGTERM`, then `SIGKILL`
///   after 2 s) and the call returns what was captured, with `Ok`; the caller reads the reason
///   from its own token. A token that is already cancelled returns `Err(Cancelled)` without
///   starting anything.
/// * `timeout`: measured from the start of the child with `clock` (so fake clocks work) and
///   handled like a cancellation, with [`ChildOutput::timed_out`] set. `None` means no limit;
///   `Some(Duration::ZERO)` stops the child at once.
/// * After the child exits, its output pipes get 1 s to reach end of file; whatever process still
///   holds them is then terminated, and as a last resort the pipes are abandoned.
///
/// Errors: `Err(Io)` when the child cannot be started (program not found, bad directory), with
/// the operating system's error; `InvalidInput` for a spec with extra pipes, which only
/// [`spawn_child`] can hand to its caller.
pub fn run_child(
    spec: &ChildSpec,
    cancel: &CancelToken,
    timeout: Option<Duration>,
    clock: &dyn Clock,
) -> RtResult<ChildOutput> {
    run_child_with(spec, cancel, timeout, clock, &KillPolicy::default())
}

/// [`run_child`] with explicit termination timings (tests use short ones).
pub fn run_child_with(
    spec: &ChildSpec,
    cancel: &CancelToken,
    timeout: Option<Duration>,
    clock: &dyn Clock,
    policy: &KillPolicy,
) -> RtResult<ChildOutput> {
    cancel.check()?;
    if !spec.extra_pipes.is_empty() {
        return Err(RtError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "run_child hands no extra pipe out; spawn_child does, through RunningChild::take_pipe",
        )));
    }
    let waker = Arc::new(Waker::new()?);
    let (ctl_tx, ctl_rx) = mailbox::<Ctl>();
    let launched = launch(spec, spec.stdin.is_some())?;
    let target = Target {
        pid: launched.child.id() as i32,
        group: spec.new_process_group,
    };
    let Launched {
        child,
        stdin,
        stdout,
        stderr,
        ..
    } = launched;

    let started = (|| -> io::Result<_> {
        let waiter = start_waiter(child, ctl_tx.clone(), None)?;
        let cap = spec.max_output_bytes;
        let mut readers = Vec::with_capacity(2);
        for (name, file) in [("zc-child-out", stdout), ("zc-child-err", stderr)] {
            let (waker, done) = (waker.clone(), ctl_tx.clone());
            readers.push(spawn_named(name, move || {
                let mut captured = Captured::default();
                pump(&file, &waker, |chunk| {
                    captured.push(chunk, cap);
                    true
                });
                drop(file);
                let _ = done.send(Ctl::ReaderDone);
                captured
            })?);
        }
        let writer = match (stdin, &spec.stdin) {
            (Some(pipe), Some(data)) => {
                let (waker, data) = (waker.clone(), data.clone());
                Some(spawn_named("zc-child-in", move || {
                    feed_stdin(pipe, &data, &waker)
                })?)
            }
            _ => None,
        };
        Ok((waiter, readers, writer))
    })();
    let (waiter, readers, writer) = match started {
        Ok(threads) => threads,
        Err(err) => {
            target.strike(libc::SIGKILL, false);
            waker.wake();
            return Err(RtError::Io(err));
        }
    };

    let stop_tx = ctl_tx.clone();
    let _cancel_hook = cancel.on_cancel(move |_| {
        let _ = stop_tx.send(Ctl::Stop(StopWhy::Cancelled));
    });
    let stop_tx = ctl_tx.clone();
    let _deadline = timeout.map(|after| {
        clock.schedule(
            after,
            Box::new(move || {
                let _ = stop_tx.send(Ctl::Stop(StopWhy::TimedOut));
            }),
        )
    });
    drop(ctl_tx);

    let verdict = supervise(&Supervision {
        ctl: &ctl_rx,
        target,
        policy: *policy,
        readers: readers.len(),
        drain: DrainMode::Terminate,
        waker: &waker,
    });
    waker.wake();
    let mut streams = readers
        .into_iter()
        .map(|reader| reader.join().unwrap_or_default());
    let stdout = streams.next().unwrap_or_default();
    let stderr = streams.next().unwrap_or_default();
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let exit = match verdict.exit {
        Some(exit) => {
            let _ = waiter.join();
            exit
        }
        None => ChildExit {
            status: None,
            signal: Some(libc::SIGKILL),
        },
    };
    Ok(ChildOutput {
        status: exit.status,
        signal: exit.signal,
        truncated: stdout.truncated || stderr.truncated,
        stdout: stdout.bytes,
        stderr: stderr.bytes,
        timed_out: verdict.first_stop == Some(StopWhy::TimedOut),
    })
}

// ---- spawn_child ----

/// A handle that can terminate a [`RunningChild`] from any thread (for example from a cancel
/// callback). Cloneable.
#[derive(Clone)]
pub struct ChildKiller {
    pid: u32,
    ctl: Sender<Ctl>,
}

impl ChildKiller {
    /// The child's process id.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Terminates the child's process tree: `SIGTERM` now, `SIGKILL` after
    /// [`KillPolicy::term_to_kill`] if anything is still alive. Returns at once; does nothing
    /// once the child's exit has been reported.
    pub fn kill_tree(&self) {
        let _ = self.ctl.send(Ctl::Stop(StopWhy::Killed));
    }

    /// Sends `SIGKILL` to the child's process tree now. Returns at once.
    pub fn kill_now(&self) {
        let _ = self.ctl.send(Ctl::KillNow);
    }
}

/// A long-lived child. Dropping it terminates the child's process tree (`SIGKILL`) unless its
/// exit has already been reported.
pub struct RunningChild {
    pid: u32,
    stdin: Option<ChildStdin>,
    events: Mailbox<ChildEvent>,
    shared: Arc<Shared>,
    killer: ChildKiller,
    waker: Arc<Waker>,
    pipes: Vec<(String, File)>,
}

/// Turns a chunk of one output stream into its event.
type EventWrap = fn(Vec<u8>) -> ChildEvent;

/// Starts a child and returns immediately; its output and exit arrive as [`ChildEvent`]s.
///
/// With `spec.stdin == Some(bytes)` the bytes are written by a helper thread and the pipe is
/// closed ([`RunningChild::stdin`] then returns `None`). With `None` the pipe stays open for the
/// caller. `spec.max_output_bytes` does not apply: the caller sees every byte.
pub fn spawn_child(spec: &ChildSpec) -> RtResult<RunningChild> {
    spawn_child_with(spec, &KillPolicy::default())
}

/// [`spawn_child`] with explicit termination timings.
pub fn spawn_child_with(spec: &ChildSpec, policy: &KillPolicy) -> RtResult<RunningChild> {
    let waker = Arc::new(Waker::new()?);
    let (ctl_tx, ctl_rx) = mailbox::<Ctl>();
    let (events_tx, events) = mailbox::<ChildEvent>();
    let shared = Shared::new();
    let launched = launch(spec, true)?;
    let pid = launched.child.id();
    let target = Target {
        pid: pid as i32,
        group: spec.new_process_group,
    };
    let Launched {
        child,
        stdin,
        stdout,
        stderr,
        pipes,
    } = launched;
    let (kept_stdin, payload) = match (&spec.stdin, stdin) {
        (Some(data), Some(pipe)) => (None, Some((pipe, data.clone()))),
        (_, pipe) => (pipe, None),
    };

    let started = (|| -> io::Result<()> {
        start_waiter(child, ctl_tx.clone(), Some(shared.clone()))?;
        let streams: [(&str, File, EventWrap); 2] = [
            ("zc-child-out", stdout, ChildEvent::Stdout),
            ("zc-child-err", stderr, ChildEvent::Stderr),
        ];
        for (name, file, wrap) in streams {
            let (waker, done, events) = (waker.clone(), ctl_tx.clone(), events_tx.clone());
            spawn_named(name, move || {
                pump(&file, &waker, |chunk| {
                    events.send(wrap(chunk.to_vec())).is_ok()
                });
                drop(file);
                let _ = done.send(Ctl::ReaderDone);
            })?;
        }
        if let Some((pipe, data)) = payload {
            let waker = waker.clone();
            spawn_named("zc-child-in", move || feed_stdin(pipe, &data, &waker))?;
        }
        let (waker, shared, policy) = (waker.clone(), shared.clone(), *policy);
        spawn_named("zc-child-sup", move || {
            let verdict = supervise(&Supervision {
                ctl: &ctl_rx,
                target,
                policy,
                readers: 2,
                drain: DrainMode::Retain,
                waker: &waker,
            });
            let exit = verdict.exit.unwrap_or(ChildExit {
                status: None,
                signal: Some(libc::SIGKILL),
            });
            shared.record_exit(exit);
            shared.settle();
            let _ = events_tx.send(ChildEvent::Exit {
                status: exit.status,
                signal: exit.signal,
            });
        })?;
        Ok(())
    })();
    if let Err(err) = started {
        target.strike(libc::SIGKILL, false);
        waker.wake();
        return Err(RtError::Io(err));
    }
    Ok(RunningChild {
        pid,
        stdin: kept_stdin,
        events,
        shared,
        killer: ChildKiller { pid, ctl: ctl_tx },
        waker,
        pipes,
    })
}

impl RunningChild {
    /// The child's process id (also its process group id when `new_process_group` was set).
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The child's standard input, while it is open and was not filled from `spec.stdin`.
    pub fn stdin(&mut self) -> Option<&mut ChildStdin> {
        self.stdin.as_mut()
    }

    /// Takes the child's standard input out of the handle, for a thread that feeds it.
    pub fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.stdin.take()
    }

    /// Closes the child's standard input (the child reads end of file).
    pub fn close_stdin(&mut self) {
        self.stdin = None;
    }

    /// Takes the parent's end of the extra pipe `env_name` (see [`ChildSpec::extra_pipe`]): `Some`
    /// once, `None` afterwards and for a name that was not asked for. An end that nobody takes is
    /// closed with this handle.
    ///
    /// A read on a taken pipe reaches its end only when every holder of the child's end is gone: the
    /// child, and whatever it started and left alive, for everything the child starts inherits that
    /// end. A reader therefore never waits on it without a limit of its own.
    pub fn take_pipe(&mut self, env_name: &str) -> Option<File> {
        let index = self.pipes.iter().position(|(name, _)| name == env_name)?;
        Some(self.pipes.swap_remove(index).1)
    }

    /// The events of the child, in the order they happened per stream; `Exit` comes after the
    /// output (see [`ChildEvent::Exit`]). `recv` returns `Err(Closed)` once everything has been
    /// delivered.
    pub fn events(&self) -> &Mailbox<ChildEvent> {
        &self.events
    }

    /// A handle that kills the child's tree from any thread.
    pub fn killer(&self) -> ChildKiller {
        self.killer.clone()
    }

    /// Terminates the process tree: `SIGTERM` now, `SIGKILL` after [`KillPolicy::term_to_kill`].
    /// Returns at once; the outcome arrives as the `Exit` event.
    pub fn kill_tree(&self) {
        self.killer.kill_tree();
    }

    /// Sends `SIGKILL` to the process tree now.
    pub fn kill_now(&self) {
        self.killer.kill_now();
    }

    /// The exit of the child itself, if it has happened (the pipes may still be open).
    pub fn try_wait(&self) -> Option<ChildExit> {
        self.shared.lock().exit
    }

    /// Blocks until the child has exited (not necessarily until its pipes closed), or until
    /// `cancel` fires with `Err(Cancelled)`.
    pub fn wait(&self, cancel: &CancelToken) -> RtResult<ChildExit> {
        let shared = self.shared.clone();
        let _wake = cancel.on_cancel(move |_| {
            drop(shared.lock());
            shared.changed.notify_all();
        });
        let mut state = self.shared.lock();
        loop {
            if let Some(exit) = state.exit {
                return Ok(exit);
            }
            cancel.check()?;
            state = self
                .shared
                .changed
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

impl Drop for RunningChild {
    fn drop(&mut self) {
        self.stdin = None;
        if !self.shared.lock().settled {
            self.killer.kill_now();
        }
        self.waker.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{FakeClock, SystemClock};
    use crate::error::CancelReason;

    fn fast() -> KillPolicy {
        KillPolicy {
            term_to_kill: Duration::from_millis(80),
            io_drain: Duration::from_millis(60),
            force_exit_after_kill: Duration::from_secs(2),
        }
    }

    fn run(spec: &ChildSpec) -> ChildOutput {
        run_child(spec, &CancelToken::new(), None, &SystemClock::new()).unwrap()
    }

    fn first_number(text: &str) -> i32 {
        text.split_whitespace().next().unwrap().parse().unwrap()
    }

    /// True once `pid` is gone, or is only a zombie waiting for its reaper.
    fn gone_within(pid: i32, limit: Duration) -> bool {
        let started = Instant::now();
        loop {
            // SAFETY: signal 0 only checks that the target exists.
            let missing = unsafe { libc::kill(pid, 0) } != 0;
            let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .map(|stat| {
                    stat.rsplit(')')
                        .next()
                        .unwrap_or("")
                        .trim_start()
                        .starts_with('Z')
                })
                .unwrap_or(false);
            if missing || zombie {
                return true;
            }
            if started.elapsed() > limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn kill_quietly(pid: i32) {
        // SAFETY: a plain `kill` of a pid read from the output of a test child.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }

    /// A scratch path in the directory `std::env::temp_dir()` names (the TMPDIR of the run).
    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("zc-child-{}-{name}", std::process::id()))
    }

    /// Blocks until a test child has created `marker` (its way of saying "I am set up"), then
    /// removes it. Keeps the tests independent of how loaded the machine is.
    fn wait_for_marker(marker: &std::path::Path) {
        let started = Instant::now();
        while !marker.exists() {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "the child never created {marker:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        std::fs::remove_file(marker).unwrap();
    }

    /// A script that runs `body`, then creates the file named by `$ZC_MARK`.
    fn marked(body: &str, marker: &std::path::Path) -> ChildSpec {
        ChildSpec::shell(body).env("ZC_MARK", marker.to_str().unwrap())
    }

    /// A failure names the case, never the invented secret.
    #[test]
    fn the_debug_text_of_a_spec_holds_no_secret() {
        let spec = ChildSpec {
            program: "run".into(),
            args: vec!["--key=invented-argument".into(), "-v".into()],
            cwd: Some("/w".into()),
            env: vec![("TOKEN".into(), "invented-value".into())],
            clear_env: true,
            stdin: Some(b"invented-input".to_vec()),
            new_process_group: true,
            max_output_bytes: 7,
            extra_pipes: vec![("PIPE_FD".into(), PipeDirection::ChildWrites)],
        };
        let text = format!("{spec:?}");
        let without = format!(
            "{:?}",
            ChildSpec {
                stdin: None,
                ..spec
            }
        );
        let whole = |stdin: &str| {
            format!(
                "ChildSpec {{ program: \"run\", args: 2 [23 bytes, 2 bytes], cwd: Some(\"/w\"), \
                 env: {{\"TOKEN\": 14 bytes}}, clear_env: true, stdin: {stdin}, \
                 new_process_group: true, max_output_bytes: 7, \
                 extra_pipes: [(\"PIPE_FD\", ChildWrites)] }}"
            )
        };
        let bytes = format!("{:?}", b"invented-input");
        let cases = [
            ("an argument", !text.contains("invented-argument")),
            ("a variable", !text.contains("invented-value")),
            ("the input", !text.contains(&bytes)),
            ("the whole text", text == whole("14 bytes")),
            ("no input", without == whole("\"absent\"")),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }

    /// A failure names the case, never the invented output.
    #[test]
    fn the_debug_texts_of_a_childs_output_hold_none_of_it() {
        let mark = b"invented-output";
        let numbers = format!("{mark:?}");
        let numbers = numbers.trim_matches(['[', ']']);
        let hides = |text: &str| !text.contains(numbers) && !text.contains("invented-output");
        let output = |stdout: &[u8], stderr: &[u8]| {
            let output = ChildOutput {
                status: Some(3),
                signal: None,
                stdout: stdout.to_vec(),
                stderr: stderr.to_vec(),
                truncated: true,
                timed_out: false,
            };
            format!("{output:?}")
        };
        let out = format!("{:?}", ChildEvent::Stdout(mark.to_vec()));
        let err = format!("{:?}", ChildEvent::Stderr(mark.to_vec()));
        let exit = ChildEvent::Exit {
            status: None,
            signal: Some(9),
        };
        let whole = "ChildOutput { status: Some(3), signal: None, stdout: 15 bytes, \
                     stderr: 0 bytes, truncated: true, timed_out: false }";
        let cases = [
            ("the standard output", hides(&output(mark, b""))),
            ("the standard error", hides(&output(b"", mark))),
            ("the whole output", output(mark, b"") == whole),
            ("a chunk of the output", hides(&out)),
            ("the whole chunk of the output", out == "Stdout(15 bytes)"),
            ("a chunk of the error", hides(&err)),
            ("the whole chunk of the error", err == "Stderr(15 bytes)"),
            (
                "the exit",
                format!("{exit:?}") == "Exit { status: None, signal: Some(9) }",
            ),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }

    #[test]
    fn captures_both_streams_and_the_exit_code() {
        let out = run(&ChildSpec::shell("echo out; echo err >&2; exit 3"));
        assert_eq!((out.status, out.signal), (Some(3), None));
        assert_eq!(
            (out.stdout_lossy().as_str(), out.stderr_lossy().as_str()),
            ("out\n", "err\n")
        );
        assert!(!out.truncated && !out.timed_out && !out.success());
        assert!(run(&ChildSpec::shell("exit 0")).success());
    }

    #[test]
    fn spawn_errors_are_reported_and_a_cancelled_token_starts_nothing() {
        let missing = run_child(
            &ChildSpec::new("zc-no-such-program"),
            &CancelToken::new(),
            None,
            &SystemClock::new(),
        );
        assert!(
            matches!(missing, Err(RtError::Io(ref err)) if err.kind() == io::ErrorKind::NotFound)
        );
        let empty = run_child(
            &ChildSpec::default(),
            &CancelToken::new(),
            None,
            &SystemClock::new(),
        );
        assert!(
            matches!(empty, Err(RtError::Io(ref err)) if err.kind() == io::ErrorKind::InvalidInput)
        );
        let token = CancelToken::new();
        token.cancel(CancelReason::User);
        let started = Instant::now();
        let result = run_child(
            &ChildSpec::shell("sleep 30"),
            &token,
            None,
            &SystemClock::new(),
        );
        assert!(matches!(
            result,
            Err(RtError::Cancelled(CancelReason::User))
        ));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn stdin_is_written_and_closed_and_absent_stdin_is_the_null_device() {
        assert_eq!(
            run(&ChildSpec::new("cat").stdin_bytes("hello")).stdout,
            b"hello"
        );
        assert!(run(&ChildSpec::new("cat")).stdout.is_empty());
        let big = vec![b'x'; 2 * 1024 * 1024];
        let out = run(&ChildSpec::new("cat")
            .stdin_bytes(big.clone())
            .max_output(4 * 1024 * 1024));
        assert_eq!(out.stdout.len(), big.len());
        assert!(!out.truncated);
        let early = run(&ChildSpec::shell("exit 7").stdin_bytes(vec![0u8; 4 * 1024 * 1024]));
        assert_eq!(early.status, Some(7));
    }

    #[test]
    fn output_beyond_the_cap_is_dropped_flagged_and_the_child_still_finishes() {
        let out = run(&ChildSpec::shell(
            "head -c 3000000 /dev/zero; head -c 3000000 /dev/zero >&2; echo done",
        )
        .max_output(1000));
        assert_eq!((out.stdout.len(), out.stderr.len()), (1000, 1000));
        assert!(out.truncated);
        assert_eq!(out.status, Some(0));
        let none = run(&ChildSpec::shell("echo data").max_output(0));
        assert!(none.stdout.is_empty() && none.truncated);
        let exact = run(&ChildSpec::shell("printf abcd").max_output(4));
        assert_eq!(exact.stdout, b"abcd");
        assert!(!exact.truncated);
    }

    #[test]
    fn working_directory_and_environment_are_applied() {
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let out = run(&ChildSpec::new("pwd").cwd(&dir));
        assert_eq!(out.stdout_lossy().trim_end(), dir.to_str().unwrap());
        let out = run(&ChildSpec::shell("echo \"$ZC_A:$ZC_B:$HOME\"")
            .env("ZC_A", "1")
            .env("ZC_B", "2")
            .clear_env());
        assert_eq!(out.stdout_lossy(), "1:2:\n");
        let out = run(&ChildSpec::shell("echo \"$ZC_A:$ZC_B\"")
            .env("ZC_A", "x")
            .env("ZC_B", "y"));
        assert_eq!(out.stdout_lossy(), "x:y\n");
        let bad = run_child(
            &ChildSpec::new("pwd").cwd("/zc-no-such-directory"),
            &CancelToken::new(),
            None,
            &SystemClock::new(),
        );
        assert!(matches!(bad, Err(RtError::Io(_))));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_child_leads_a_new_session_and_group_only_when_asked() {
        fn group_and_session(spec: &ChildSpec) -> (i32, i32, i32) {
            let out = run(spec);
            let text = out.stdout_lossy();
            let fields: Vec<&str> = text
                .rsplit(')')
                .next()
                .unwrap()
                .split_whitespace()
                .collect();
            (
                first_number(&text),
                fields[2].parse().unwrap(),
                fields[3].parse().unwrap(),
            )
        }
        let (pid, group, session) = group_and_session(&ChildSpec::shell("cat /proc/$$/stat"));
        assert_eq!((group, session), (pid, pid));
        let (pid, group, session) =
            group_and_session(&ChildSpec::shell("cat /proc/$$/stat").process_group(false));
        // SAFETY: `getpgrp` and `getsid` take no meaningful arguments here and cannot fail.
        let (own_group, own_session) = unsafe { (libc::getpgrp(), libc::getsid(0)) };
        assert_ne!(pid, group);
        assert_eq!((group, session), (own_group, own_session));
    }

    #[test]
    fn a_timeout_on_the_system_clock_stops_the_child() {
        let started = Instant::now();
        let out = run_child(
            &ChildSpec::new("sleep").arg("30"),
            &CancelToken::new(),
            Some(Duration::from_millis(100)),
            &SystemClock::new(),
        )
        .unwrap();
        let took = started.elapsed();
        assert!(out.timed_out && out.status.is_none() && !out.success());
        assert_eq!(out.signal, Some(libc::SIGTERM));
        assert!(
            took >= Duration::from_millis(99) && took < Duration::from_secs(5),
            "took {took:?}"
        );
        let immediate = run_child(
            &ChildSpec::new("sleep").arg("30"),
            &CancelToken::new(),
            Some(Duration::ZERO),
            &SystemClock::new(),
        )
        .unwrap();
        assert!(immediate.timed_out);
    }

    #[test]
    fn a_fake_clock_decides_when_the_timeout_fires_and_the_whole_group_dies() {
        let marker = scratch("fake-timeout");
        let spec = marked(
            "echo started; sleep 30 & echo $!; : > \"$ZC_MARK\"; wait",
            &marker,
        );
        let clock = FakeClock::new(0);
        let remote = clock.clone();
        let worker = std::thread::spawn(move || {
            run_child(
                &spec,
                &CancelToken::new(),
                Some(Duration::from_secs(3600)),
                &remote,
            )
        });
        wait_for_marker(&marker);
        let waiting = Instant::now();
        while clock.pending_tasks() == 0 {
            assert!(
                waiting.elapsed() < Duration::from_secs(20),
                "the timeout was never scheduled"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!worker.is_finished());
        clock.advance(Duration::from_secs(3601));
        let out = worker.join().unwrap().unwrap();
        assert!(out.timed_out && out.status.is_none());
        assert_eq!(out.signal, Some(libc::SIGTERM));
        let text = out.stdout_lossy();
        assert!(text.starts_with("started\n"), "got {text:?}");
        let background = first_number(text.lines().nth(1).unwrap());
        assert!(
            gone_within(background, Duration::from_millis(150)),
            "background job {background} survived"
        );
    }

    #[test]
    fn cancellation_kills_the_tree_and_still_returns_the_output() {
        let marker = scratch("cancel");
        let spec = marked("echo before; : > \"$ZC_MARK\"; sleep 30", &marker);
        let token = CancelToken::new();
        let remote = token.clone();
        let canceller = std::thread::spawn(move || {
            wait_for_marker(&marker);
            remote.cancel(CancelReason::User);
        });
        let started = Instant::now();
        let out = run_child(&spec, &token, None, &SystemClock::new()).unwrap();
        canceller.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(20));
        assert!(!out.timed_out);
        assert_eq!(out.signal, Some(libc::SIGTERM));
        assert_eq!(out.stdout_lossy(), "before\n");
    }

    #[test]
    fn a_child_that_ignores_sigterm_is_escalated_to_sigkill() {
        let child = spawn_child_with(
            &ChildSpec::shell("trap '' TERM; echo ready; while :; do sleep 1; done"),
            &fast(),
        )
        .unwrap();
        let never = CancelToken::new();
        assert_eq!(
            child.events().recv(&never).unwrap(),
            ChildEvent::Stdout(b"ready\n".to_vec())
        );
        let started = Instant::now();
        child.kill_tree();
        let exit = loop {
            if let ChildEvent::Exit { status, signal } = child.events().recv(&never).unwrap() {
                break (status, signal);
            }
        };
        let took = started.elapsed();
        assert_eq!(exit, (None, Some(libc::SIGKILL)));
        assert!(
            took >= Duration::from_millis(70) && took < Duration::from_secs(5),
            "took {took:?}"
        );
    }

    #[test]
    fn a_descendant_that_keeps_the_pipe_open_is_terminated_after_the_leader_exits() {
        let started = Instant::now();
        let out = run_child_with(
            &ChildSpec::shell("sleep 30 & echo $!"),
            &CancelToken::new(),
            None,
            &SystemClock::new(),
            &fast(),
        )
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(out.status, Some(0));
        assert!(!out.timed_out);
        let background = first_number(&out.stdout_lossy());
        assert!(
            gone_within(background, Duration::from_millis(150)),
            "descendant {background} survived"
        );
    }

    #[test]
    fn a_survivor_outside_the_group_cannot_hold_the_call_for_ever() {
        if Command::new("setsid")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            eprintln!("skipped: no setsid program");
            return;
        }
        let started = Instant::now();
        let out = run_child_with(
            &ChildSpec::shell("setsid sleep 30 </dev/null & echo $!"),
            &CancelToken::new(),
            None,
            &SystemClock::new(),
            &fast(),
        )
        .unwrap();
        let took = started.elapsed();
        let survivor = first_number(&out.stdout_lossy());
        assert_eq!(out.status, Some(0));
        assert!(took < Duration::from_secs(5), "took {took:?}");
        kill_quietly(survivor);
    }

    #[test]
    fn without_a_process_group_the_tree_is_found_through_the_process_table() {
        let marker = scratch("no-group");
        let spec =
            marked("sleep 30 & echo $!; : > \"$ZC_MARK\"; wait", &marker).process_group(false);
        let token = CancelToken::new();
        let remote = token.clone();
        let canceller = std::thread::spawn(move || {
            wait_for_marker(&marker);
            remote.cancel(CancelReason::Shutdown);
        });
        let out = run_child_with(&spec, &token, None, &SystemClock::new(), &fast()).unwrap();
        canceller.join().unwrap();
        assert_eq!(out.signal, Some(libc::SIGTERM));
        let background = first_number(&out.stdout_lossy());
        assert!(
            gone_within(background, Duration::from_millis(150)),
            "descendant {background} survived"
        );
    }

    #[test]
    fn spawned_child_reports_output_then_exit_in_order() {
        let child = spawn_child(&ChildSpec::shell("echo a; echo b >&2; exit 5")).unwrap();
        let never = CancelToken::new();
        let (mut out, mut err, mut exit) = (Vec::new(), Vec::new(), None);
        while exit.is_none() {
            match child.events().recv(&never).unwrap() {
                ChildEvent::Stdout(chunk) => out.extend(chunk),
                ChildEvent::Stderr(chunk) => err.extend(chunk),
                ChildEvent::Exit { status, signal } => exit = Some((status, signal)),
            }
        }
        assert_eq!(
            (out, err, exit),
            (b"a\n".to_vec(), b"b\n".to_vec(), Some((Some(5), None)))
        );
        assert_eq!(
            child.try_wait(),
            Some(ChildExit {
                status: Some(5),
                signal: None
            })
        );
        assert!(matches!(child.events().recv(&never), Err(RtError::Closed)));
    }

    #[test]
    fn spawned_child_talks_through_stdin_until_it_is_closed() {
        let mut child = spawn_child(&ChildSpec::new("cat")).unwrap();
        let never = CancelToken::new();
        child.stdin().unwrap().write_all(b"ping\n").unwrap();
        assert_eq!(
            child.events().recv(&never).unwrap(),
            ChildEvent::Stdout(b"ping\n".to_vec())
        );
        child.close_stdin();
        assert!(child.stdin().is_none());
        let exit = child.wait(&never).unwrap();
        assert_eq!(
            exit,
            ChildExit {
                status: Some(0),
                signal: None
            }
        );
        assert_eq!(
            child.events().recv(&never).unwrap(),
            ChildEvent::Exit {
                status: Some(0),
                signal: None
            }
        );
        let prefilled = spawn_child(&ChildSpec::new("cat").stdin_bytes("once")).unwrap();
        assert_eq!(
            prefilled.events().recv(&never).unwrap(),
            ChildEvent::Stdout(b"once".to_vec())
        );
    }

    #[test]
    fn kill_tree_and_the_killer_handle_end_a_spawned_child() {
        let child = spawn_child(&ChildSpec::shell("sleep 30 & echo $!; wait")).unwrap();
        let never = CancelToken::new();
        let ChildEvent::Stdout(chunk) = child.events().recv(&never).unwrap() else {
            panic!("expected output")
        };
        let background = first_number(&String::from_utf8_lossy(&chunk));
        let killer = child.killer();
        assert_eq!(killer.pid(), child.pid());
        std::thread::spawn(move || killer.kill_tree())
            .join()
            .unwrap();
        let exit = child.wait(&never).unwrap();
        assert_eq!((exit.status, exit.signal), (None, Some(libc::SIGTERM)));
        assert!(gone_within(background, Duration::from_millis(150)));
        let waiting = CancelToken::new();
        let sleeper = spawn_child(&ChildSpec::new("sleep").arg("30")).unwrap();
        let remote = waiting.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            remote.cancel(CancelReason::User);
        });
        assert!(sleeper.wait(&waiting).unwrap_err().is_cancelled());
        canceller.join().unwrap();
        sleeper.kill_now();
        assert_eq!(sleeper.wait(&never).unwrap().signal, Some(libc::SIGKILL));
    }

    #[test]
    fn dropping_a_running_child_kills_it_and_a_settled_child_is_left_alone() {
        let child = spawn_child(&ChildSpec::shell("echo $$; sleep 30")).unwrap();
        let never = CancelToken::new();
        let ChildEvent::Stdout(chunk) = child.events().recv(&never).unwrap() else {
            panic!("expected output")
        };
        let pid = first_number(&String::from_utf8_lossy(&chunk));
        drop(child);
        assert!(gone_within(pid, Duration::from_millis(150)));
        let done = spawn_child(&ChildSpec::shell("exit 0")).unwrap();
        while !matches!(done.events().recv(&never), Ok(ChildEvent::Exit { .. })) {}
        drop(done);
    }

    #[test]
    fn a_pipe_held_by_a_descendant_does_not_delay_the_exit_event_for_ever() {
        let policy = fast();
        let child = spawn_child_with(&ChildSpec::shell("sleep 30 & echo $!"), &policy).unwrap();
        let never = CancelToken::new();
        let started = Instant::now();
        let mut background = 0;
        loop {
            match child.events().recv(&never).unwrap() {
                ChildEvent::Stdout(chunk) => {
                    background = first_number(&String::from_utf8_lossy(&chunk))
                }
                ChildEvent::Exit { status, .. } => {
                    assert_eq!(status, Some(0));
                    break;
                }
                ChildEvent::Stderr(_) => {}
            }
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        child.kill_tree();
        drop(child);
        kill_quietly(background);
    }

    #[test]
    fn process_table_parsing_and_descendant_search() {
        assert_eq!(parent_from_stat("42 (cat) S 7 42 42 0 -1"), Some(7));
        assert_eq!(parent_from_stat("42 (a b) c (d) R 9 1 1"), Some(9));
        assert_eq!(parent_from_stat("garbage"), None);
        assert_eq!(
            parse_ps_table("  10   1\n 11  10\nnot numbers\n12 10 extra\n"),
            vec![(10, 1), (11, 10)]
        );
        let table = [
            (10, 1),
            (11, 10),
            (12, 10),
            (13, 11),
            (14, 13),
            (99, 98),
            (15, 14),
            (1, 0),
            (16, 10),
        ];
        assert_eq!(
            collect_descendants(&table, 10, 15),
            vec![11, 12, 16, 13, 14]
        );
        assert!(collect_descendants(&table, 50, 0).is_empty());
        assert_eq!(collect_descendants(&[(5, 4), (4, 5)], 4, 0), vec![5]);
    }

    #[test]
    fn signal_process_tree_ignores_unsafe_roots_and_dead_processes() {
        signal_process_tree(0, libc::SIGKILL, true);
        signal_process_tree(1, libc::SIGKILL, true);
        signal_process_tree(-5, libc::SIGKILL, true);
        // SAFETY: `getpgrp` takes no arguments and cannot fail.
        signal_process_tree(unsafe { libc::getpgrp() }, 0, true);
        signal_process_tree(i32::MAX - 1, libc::SIGTERM, true);
        assert!(!group_alive(i32::MAX - 1));
    }

    /// The hard limit of every wait on an extra pipe or on its child.
    const LIMIT: Duration = Duration::from_secs(10);

    /// Reads a pipe to its end, or gives `None` when the end does not come within the limit.
    fn read_to_the_end(pipe: &mut File) -> Option<String> {
        let until = Instant::now() + LIMIT;
        let mut bytes = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let ready = poll_fds(&[(pipe.as_raw_fd(), Interest::Read)], Some(left)).unwrap();
            if ready.is_empty() {
                return None;
            }
            match pipe.read(&mut chunk).unwrap() {
                0 => return Some(String::from_utf8(bytes).unwrap()),
                count => bytes.extend_from_slice(&chunk[..count]),
            }
        }
    }

    /// The next chunk of the child's standard output; its exit, or nothing within the limit, fails.
    fn next_output(child: &RunningChild) -> String {
        match child.events().recv_timeout(LIMIT, &CancelToken::new()) {
            Ok(Some(ChildEvent::Stdout(chunk))) => String::from_utf8(chunk).unwrap(),
            other => panic!("no output but {other:?}"),
        }
    }

    /// What the child still writes to its standard output until it exits, or `None` when it does not
    /// exit within the limit.
    fn output_until_exit(child: &RunningChild) -> Option<String> {
        let until = Instant::now() + LIMIT;
        let mut out = Vec::new();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match child
                .events()
                .recv_timeout(left, &CancelToken::new())
                .unwrap()?
            {
                ChildEvent::Stdout(chunk) => out.extend(chunk),
                ChildEvent::Stderr(chunk) => panic!("{}", String::from_utf8_lossy(&chunk)),
                ChildEvent::Exit { .. } => return Some(String::from_utf8(out).unwrap()),
            }
        }
    }

    /// The parent reads to the end while the child's handle lives: the parent's copy of the child's
    /// end has fallen.
    #[test]
    fn a_child_writes_into_its_extra_pipe_and_the_parent_reads_to_the_end() {
        let spec = ChildSpec::shell("printf 'through %s' it >\"/dev/fd/$OUT_FD\"")
            .extra_pipe("OUT_FD", PipeDirection::ChildWrites);
        let mut child = spawn_child(&spec).unwrap();
        let mut pipe = child.take_pipe("OUT_FD").unwrap();
        assert_eq!(read_to_the_end(&mut pipe).as_deref(), Some("through it"));
    }

    #[test]
    fn a_child_reads_its_extra_pipe_to_the_end_once_the_parent_drops_it() {
        let spec = ChildSpec::shell("cat <\"/dev/fd/$IN_FD\"; echo .")
            .extra_pipe("IN_FD", PipeDirection::ChildReads);
        let mut child = spawn_child(&spec).unwrap();
        let mut pipe = child.take_pipe("IN_FD").unwrap();
        pipe.write_all(b"to the child").unwrap();
        drop(pipe);
        assert_eq!(
            output_until_exit(&child).as_deref(),
            Some("to the child.\n")
        );
    }

    /// The flags are the ones the kernel shows for each descriptor of the child itself.
    #[cfg(target_os = "linux")]
    #[test]
    fn both_ends_of_a_child_are_open_and_block() {
        let show = "while read -r key value; do [ \"$key\" != flags: ] || echo \"$value\"; done";
        let spec = ChildSpec::shell(format!(
            "for fd in \"$IN_FD\" \"$OUT_FD\"; do {show} <\"/proc/$$/fdinfo/$fd\"; done"
        ))
        .extra_pipe("OUT_FD", PipeDirection::ChildWrites)
        .extra_pipe("IN_FD", PipeDirection::ChildReads);
        let child = spawn_child(&spec).unwrap();
        let shown = output_until_exit(&child).unwrap();
        let of_interest = libc::O_ACCMODE | libc::O_NONBLOCK | libc::O_CLOEXEC;
        let flags: Vec<c_int> = shown
            .lines()
            .map(|line| c_int::from_str_radix(line, 8).unwrap() & of_interest)
            .collect();
        assert_eq!(flags, [libc::O_RDONLY, libc::O_WRONLY]);
    }

    /// Both ends of a pipe show the same name in the table of descriptors. The numbers prove nothing:
    /// one that fell free in the parent is given out again.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_second_child_holds_no_end_of_the_first_ones_pipe() {
        let spec = ChildSpec::shell("echo \"$IN_FD\"; cat <\"/dev/fd/$IN_FD\"; echo end")
            .extra_pipe("IN_FD", PipeDirection::ChildReads);
        let mut first = spawn_child(&spec).unwrap();
        let pipe = first.take_pipe("IN_FD").unwrap();
        let name = std::fs::read_link(format!("/proc/self/fd/{}", pipe.as_raw_fd())).unwrap();
        let number = first_number(&next_output(&first));
        let held = std::fs::read_link(format!("/proc/{}/fd/{number}", first.pid())).unwrap();
        assert_eq!(held, name, "the first child holds its end");

        let second = spawn_child(&ChildSpec::shell(
            "for fd in /proc/$$/fd/*; do readlink \"$fd\"; done; echo all; read -r line",
        ))
        .unwrap();
        let mut table = String::new();
        while !table.ends_with("all\n") {
            table.push_str(&next_output(&second));
        }
        let name = name.to_str().unwrap();
        assert!(name.starts_with("pipe:["), "{name}");
        assert!(!table.contains(name), "{name} among\n{table}");
        drop(pipe);
        assert_eq!(output_until_exit(&first).as_deref(), Some("end\n"));
        assert_eq!(second.try_wait(), None, "the second child still lives");
    }

    #[test]
    fn a_wrong_name_of_an_extra_pipe_starts_nothing() {
        let writes = PipeDirection::ChildWrites;
        let spec = || ChildSpec::shell("exit 0");
        let cases = [
            (
                spec().extra_pipe("", writes),
                "the name of an extra pipe is empty",
            ),
            (
                spec().extra_pipe("A=B", writes),
                "the name \"A=B\" of an extra pipe holds '=' or NUL",
            ),
            (
                spec().extra_pipe("A\0", writes),
                "the name \"A\\0\" of an extra pipe holds '=' or NUL",
            ),
            (
                spec()
                    .extra_pipe("A", writes)
                    .extra_pipe("A", PipeDirection::ChildReads),
                "two extra pipes have the name \"A\"",
            ),
            (
                spec().env("A", "1").extra_pipe("A", writes),
                "the environment of the child sets the name \"A\" of an extra pipe",
            ),
        ];
        let mut answers = Vec::new();
        for (spec, text) in &cases {
            let answer = match spawn_child(spec) {
                Err(RtError::Io(err)) => (err.kind(), err.to_string()),
                Err(other) => panic!("{other:?}"),
                Ok(_) => (io::ErrorKind::Other, "started".to_string()),
            };
            answers.push((answer, (io::ErrorKind::InvalidInput, text.to_string())));
        }
        for (answer, wanted) in answers {
            assert_eq!(answer, wanted);
        }
    }

    #[test]
    fn take_pipe_gives_each_name_once() {
        let spec = ChildSpec::shell("exit 0")
            .extra_pipe("ONE", PipeDirection::ChildWrites)
            .extra_pipe("TWO", PipeDirection::ChildReads);
        let mut child = spawn_child(&spec).unwrap();
        let taken =
            ["OTHER", "TWO", "TWO", "ONE", "ONE"].map(|name| child.take_pipe(name).is_some());
        assert_eq!(taken, [false, true, false, true, false]);
    }

    #[test]
    fn an_extra_pipe_works_without_a_session_of_the_childs_own() {
        let spec = ChildSpec::shell("cat <\"/dev/fd/$IN_FD\"; echo .")
            .extra_pipe("IN_FD", PipeDirection::ChildReads)
            .process_group(false);
        let mut child = spawn_child(&spec).unwrap();
        // SAFETY: `getsid` takes a process id and touches no memory.
        let sessions = unsafe { (libc::getsid(child.pid() as i32), libc::getsid(0)) };
        assert_eq!(sessions.0, sessions.1);
        let mut pipe = child.take_pipe("IN_FD").unwrap();
        pipe.write_all(b"same session").unwrap();
        drop(pipe);
        assert_eq!(
            output_until_exit(&child).as_deref(),
            Some("same session.\n")
        );
    }

    #[test]
    fn run_child_refuses_extra_pipes() {
        let spec = ChildSpec::shell("exit 0").extra_pipe("A", PipeDirection::ChildWrites);
        let answer = run_child(&spec, &CancelToken::new(), None, &SystemClock::new());
        let Err(RtError::Io(err)) = answer else {
            panic!("it ran: {answer:?}");
        };
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(
            err.to_string(),
            "run_child hands no extra pipe out; spawn_child does, through RunningChild::take_pipe"
        );
    }

    #[test]
    fn a_program_that_does_not_exist_is_reported_with_extra_pipes_too() {
        let spec = ChildSpec::new("/nonexistent/program")
            .extra_pipe("OUT_FD", PipeDirection::ChildWrites)
            .extra_pipe("IN_FD", PipeDirection::ChildReads);
        for _ in 0..200 {
            let answer = spawn_child(&spec).map(drop);
            assert!(
                matches!(&answer, Err(RtError::Io(err)) if err.kind() == io::ErrorKind::NotFound),
                "{answer:?}"
            );
        }
    }

    #[test]
    fn kill_tree_ends_a_child_that_waits_in_a_read_and_the_parents_read_ends() {
        let spec = ChildSpec::shell("echo ready; cat <\"/dev/fd/$IN_FD\"")
            .extra_pipe("OUT_FD", PipeDirection::ChildWrites)
            .extra_pipe("IN_FD", PipeDirection::ChildReads);
        let mut child = spawn_child_with(&spec, &fast()).unwrap();
        let _held_open = child.take_pipe("IN_FD").unwrap();
        let mut pipe = child.take_pipe("OUT_FD").unwrap();
        assert_eq!(next_output(&child), "ready\n");
        child.kill_tree();
        assert_eq!(read_to_the_end(&mut pipe).as_deref(), Some(""));
        assert_eq!(output_until_exit(&child).as_deref(), Some(""));
    }
}
