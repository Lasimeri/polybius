//! Pseudo-terminals: a child that believes it runs in a real terminal.
//!
//! [`Pty::spawn`] opens a pseudo-terminal pair, starts the child on the slave side as a session
//! leader with the slave as its controlling terminal, and keeps the master side. Everything the
//! child writes to its terminal is read from the master; everything written to the master is
//! input to the child, processed by the kernel's line discipline (echo, `^C`, line editing) like
//! typed keys. The test kit's terminal driver and the interactive shell features are built on
//! it.
//!
//! The port uses `openpty` plus `setsid` and `TIOCSCTTY` in a `pre_exec` hook of
//! [`std::process::Command`] rather than `forkpty`: the standard library's spawn path is the
//! one place that is careful about forking a multi-threaded process (it prepares the
//! environment and arguments before the fork and reports an `exec` failure back as an error).
//!
//! Unix only (Linux and macOS); Windows is out of scope for the port for now.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use libc::c_int;

use crate::child::{ChildExit, ChildSpec, signal_process_tree};
use crate::error::{RtError, RtResult};
use crate::poll::{Interest, poll_fds, set_cloexec};

fn os_error() -> RtError {
    RtError::Io(io::Error::last_os_error())
}

/// Where the reaping of the child stands.
#[derive(Debug, Clone, Copy)]
enum Reaping {
    /// Nobody is waiting and the child has not been reaped.
    Idle,
    /// One thread is blocked in `waitpid`; the others wait for it on the condition variable.
    Busy,
    /// The child has been reaped.
    Done(ChildExit),
}

/// A child process on a pseudo-terminal. All methods take `&self`, so one thread can read the
/// output while another types, resizes or kills (share it in an `Arc`).
///
/// Dropping the `Pty` kills the child's process tree with `SIGKILL` if it has not exited, reaps
/// it and closes the terminal.
#[derive(Debug)]
pub struct Pty {
    master: OwnedFd,
    pid: i32,
    state: Mutex<Reaping>,
    changed: Condvar,
}

impl Pty {
    /// Starts `spec` on a new pseudo-terminal of `rows` by `cols` character cells.
    ///
    /// The program, arguments, working directory and environment of `spec` are honoured. The
    /// child always leads a new session and process group (so `spec.new_process_group` is
    /// irrelevant), `spec.stdin` is ignored (type input with [`Pty::write`]) and
    /// `spec.max_output_bytes` is ignored (the reader decides how much to keep). The terminal
    /// starts with the kernel's default settings: echo on, canonical mode on, `^C` interrupts.
    ///
    /// Errors: `Err(Io)` when no pseudo-terminal can be opened or the child cannot be started
    /// (program not found, bad directory).
    pub fn spawn(spec: &ChildSpec, rows: u16, cols: u16) -> RtResult<Pty> {
        if spec.program.is_empty() {
            return Err(RtError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty program name",
            )));
        }
        let size = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let (mut master_fd, mut slave_fd): (c_int, c_int) = (-1, -1);
        // SAFETY: both descriptor pointers refer to live `c_int`s that `openpty` fills in; the
        // name and termios arguments are null (not wanted, kernel defaults) and `size` is a live
        // `winsize`.
        let rc = unsafe {
            libc::openpty(
                &mut master_fd,
                &mut slave_fd,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &size,
            )
        };
        if rc != 0 {
            return Err(os_error());
        }
        // SAFETY: `openpty` succeeded, so both descriptors are open and owned by nobody else.
        let (master, slave) = unsafe {
            (
                OwnedFd::from_raw_fd(master_fd),
                OwnedFd::from_raw_fd(slave_fd),
            )
        };
        set_cloexec(master.as_raw_fd())?;
        set_cloexec(slave.as_raw_fd())?;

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
        command
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // SAFETY: the closure runs between fork and exec and calls only `setsid` and `ioctl`,
        // both async-signal-safe; it allocates nothing and takes no lock. Descriptor 0 is the
        // slave at this point (the standard library sets up stdio before it runs the hooks).
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn()?;
        let pid = child.id() as i32;
        // The parent's copies of the slave live inside `command`; they must be closed now, or the
        // master would never see the terminal hang up when the child exits. Dropping the standard
        // library's `Child` neither waits for nor kills the process: this type reaps it.
        drop(command);
        drop(child);
        Ok(Pty {
            master,
            pid,
            state: Mutex::new(Reaping::Idle),
            changed: Condvar::new(),
        })
    }

    /// The child's process id, which is also its process group id and its session id.
    pub fn pid(&self) -> u32 {
        self.pid as u32
    }

    /// The master descriptor, for polling together with other descriptors
    /// ([`crate::poll::poll_fds`]). Do not close it, and do not read it while another thread
    /// reads through [`Pty::read`].
    pub fn master_fd(&self) -> RawFd {
        self.master.as_raw_fd()
    }

    /// Reads what the child wrote to its terminal, blocking until there is something. Returns
    /// `Ok(0)` at the end of the output: the child and every other holder of the terminal are
    /// gone (the kernel reports that as `EIO`, which this call turns into the usual end of file).
    pub fn read(&self, buf: &mut [u8]) -> RtResult<usize> {
        loop {
            // SAFETY: `buf` is a live writable buffer of the length passed; the master is a valid
            // open descriptor owned by `self`.
            let count =
                unsafe { libc::read(self.master.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if count >= 0 {
                return Ok(count as usize);
            }
            let err = io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::EINTR) => continue,
                Some(libc::EIO) => return Ok(0),
                _ => return Err(RtError::Io(err)),
            }
        }
    }

    /// Like [`Pty::read`] but waits at most `timeout` (`None` waits for ever): `Ok(None)` when
    /// nothing arrived in time, `Ok(Some(0))` at the end of the output.
    pub fn read_timeout(
        &self,
        buf: &mut [u8],
        timeout: Option<Duration>,
    ) -> RtResult<Option<usize>> {
        let ready = poll_fds(&[(self.master.as_raw_fd(), Interest::Read)], timeout)?;
        if ready.is_empty() {
            return Ok(None);
        }
        self.read(buf).map(Some)
    }

    /// Types `data` into the terminal and returns how many bytes were accepted. Blocks while the
    /// terminal's input queue is full. `Err(Closed)` once the terminal has hung up.
    pub fn write(&self, data: &[u8]) -> RtResult<usize> {
        loop {
            // SAFETY: `data` is a live buffer of the length passed; the master is a valid open
            // descriptor owned by `self`.
            let count =
                unsafe { libc::write(self.master.as_raw_fd(), data.as_ptr().cast(), data.len()) };
            if count >= 0 {
                return Ok(count as usize);
            }
            let err = io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::EINTR) => continue,
                Some(libc::EIO | libc::EPIPE) => return Err(RtError::Closed),
                _ => return Err(RtError::Io(err)),
            }
        }
    }

    /// Types all of `data`, in as many writes as it takes.
    pub fn write_all(&self, data: &[u8]) -> RtResult<()> {
        let mut rest = data;
        while !rest.is_empty() {
            let count = self.write(rest)?;
            rest = &rest[count..];
        }
        Ok(())
    }

    /// Changes the terminal size. The kernel sends `SIGWINCH` to the terminal's foreground
    /// process group, so the child learns about it the way it would in a resized window.
    pub fn resize(&self, rows: u16, cols: u16) -> RtResult<()> {
        let size = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: `TIOCSWINSZ` reads one `winsize` through the pointer, which refers to a live
        // struct; the master is a valid open descriptor owned by `self`.
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &size) } == -1 {
            return Err(os_error());
        }
        Ok(())
    }

    /// The current terminal size as `(rows, cols)`.
    pub fn size(&self) -> RtResult<(u16, u16)> {
        // SAFETY: all-zero is a valid `winsize`; `TIOCGWINSZ` fills it in through the pointer.
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        // SAFETY: the pointer refers to the live struct above; the master is a valid open
        // descriptor owned by `self`.
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCGWINSZ as _, &mut size) } == -1 {
            return Err(os_error());
        }
        Ok((size.ws_row, size.ws_col))
    }

    fn state(&self) -> MutexGuard<'_, Reaping> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Sends `signo` to the child's process tree (its group and every descendant). A child that
    /// has already been reaped is not signalled by pid (the number may have been recycled); only
    /// what is left of its process group is.
    pub fn signal(&self, signo: c_int) -> RtResult<()> {
        let reaped = matches!(*self.state(), Reaping::Done(_));
        if !reaped {
            signal_process_tree(self.pid, signo, true);
        } else if self.pid > 1 {
            // SAFETY: `kill` takes two integers; the target is the negated group id of our own
            // child (greater than 1), never 0 or -1.
            unsafe { libc::kill(-self.pid, signo) };
        }
        Ok(())
    }

    /// Kills the child's process tree with `SIGKILL`. Returns at once; [`Pty::wait`] collects the
    /// exit.
    pub fn kill(&self) -> RtResult<()> {
        self.signal(libc::SIGKILL)
    }

    fn reap(&self, block: bool) -> RtResult<Option<ChildExit>> {
        loop {
            let mut raw: c_int = 0;
            let flags = if block { 0 } else { libc::WNOHANG };
            // SAFETY: `raw` is a live `c_int` that `waitpid` fills in; the pid is our own child.
            let rc = unsafe { libc::waitpid(self.pid, &mut raw, flags) };
            if rc == self.pid {
                return Ok(Some(ChildExit::from(ExitStatus::from_raw(raw))));
            }
            if rc == 0 {
                return Ok(None);
            }
            let err = io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::EINTR) => continue,
                // Someone else reaped it (SIGCHLD ignored, or a foreign `waitpid`): no status.
                Some(libc::ECHILD) => {
                    return Ok(Some(ChildExit {
                        status: None,
                        signal: None,
                    }));
                }
                _ => return Err(RtError::Io(err)),
            }
        }
    }

    /// The exit of the child if it has already happened, without waiting.
    pub fn try_wait(&self) -> RtResult<Option<ChildExit>> {
        let mut state = self.state();
        match *state {
            Reaping::Done(exit) => Ok(Some(exit)),
            Reaping::Busy => Ok(None),
            Reaping::Idle => {
                let result = self.reap(false)?;
                if let Some(exit) = result {
                    *state = Reaping::Done(exit);
                    self.changed.notify_all();
                }
                Ok(result)
            }
        }
    }

    /// Blocks until the child has exited and returns how. Any number of threads may wait.
    pub fn wait(&self) -> RtResult<ChildExit> {
        let mut state = self.state();
        loop {
            match *state {
                Reaping::Done(exit) => return Ok(exit),
                Reaping::Busy => {
                    state = self
                        .changed
                        .wait(state)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                Reaping::Idle => {
                    *state = Reaping::Busy;
                    drop(state);
                    let result = self.reap(true);
                    state = self.state();
                    match result {
                        Ok(Some(exit)) => {
                            *state = Reaping::Done(exit);
                            self.changed.notify_all();
                            return Ok(exit);
                        }
                        Ok(None) | Err(_) => {
                            *state = Reaping::Idle;
                            self.changed.notify_all();
                            return result.and_then(|_| {
                                Err(RtError::Other("waitpid returned no status".into()))
                            });
                        }
                    }
                }
            }
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        let reaped = matches!(*self.state(), Reaping::Done(_));
        if !reaped {
            signal_process_tree(self.pid, libc::SIGKILL, true);
            let _ = self.reap(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    /// Reads from the terminal until `needle` has appeared or `limit` has passed.
    fn read_until(pty: &Pty, needle: &str, limit: Duration) -> String {
        let started = Instant::now();
        let mut seen = Vec::new();
        let mut buffer = [0u8; 4096];
        while !String::from_utf8_lossy(&seen).contains(needle) {
            let left = limit.saturating_sub(started.elapsed());
            match pty.read_timeout(&mut buffer, Some(left)).unwrap() {
                Some(0) | None => break,
                Some(count) => seen.extend_from_slice(&buffer[..count]),
            }
        }
        String::from_utf8_lossy(&seen).into_owned()
    }

    fn read_to_end(pty: &Pty) -> String {
        let mut seen = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            match pty.read(&mut buffer).unwrap() {
                0 => return String::from_utf8_lossy(&seen).into_owned(),
                count => seen.extend_from_slice(&buffer[..count]),
            }
        }
    }

    const LIMIT: Duration = Duration::from_secs(10);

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

    #[test]
    fn typed_input_is_echoed_by_the_terminal_and_answered_by_the_child() {
        let pty = Pty::spawn(&ChildSpec::new("cat"), 24, 80).unwrap();
        pty.write_all(b"hi\n").unwrap();
        let seen = read_until(&pty, "hi\r\nhi\r\n", LIMIT);
        assert!(
            seen.contains("hi\r\nhi\r\n"),
            "echo plus cat's own output expected, got {seen:?}"
        );
        pty.write_all(&[0x04]).unwrap();
        assert_eq!(
            pty.wait().unwrap(),
            ChildExit {
                status: Some(0),
                signal: None
            }
        );
    }

    #[test]
    fn the_child_sees_a_terminal_and_the_end_of_output_reads_as_zero() {
        let pty = Pty::spawn(
            &ChildSpec::shell("test -t 0 && test -t 1 && test -t 2 && echo tty; exit 4"),
            24,
            80,
        )
        .unwrap();
        let all = read_to_end(&pty);
        assert_eq!(all, "tty\r\n");
        let mut buffer = [0u8; 16];
        assert_eq!(pty.read(&mut buffer).unwrap(), 0);
        let exit = pty.wait().unwrap();
        assert_eq!((exit.status, exit.signal), (Some(4), None));
        assert_eq!(pty.try_wait().unwrap(), Some(exit));
    }

    #[test]
    fn the_size_is_set_at_start_and_changed_by_resize() {
        let pty = Pty::spawn(&ChildSpec::shell("stty size; read line; stty size"), 24, 80).unwrap();
        let first = read_until(&pty, "24 80\r\n", LIMIT);
        assert!(first.contains("24 80\r\n"), "got {first:?}");
        assert_eq!(pty.size().unwrap(), (24, 80));
        pty.resize(40, 132).unwrap();
        assert_eq!(pty.size().unwrap(), (40, 132));
        pty.write_all(b"\n").unwrap();
        let second = read_until(&pty, "40 132\r\n", LIMIT);
        assert!(second.contains("40 132\r\n"), "got {second:?}");
        assert_eq!(pty.wait().unwrap().status, Some(0));
    }

    #[test]
    fn a_resize_reaches_the_child_as_sigwinch() {
        let script = "trap 'echo winch' WINCH; echo ready; while :; do sleep 0.02; done";
        let pty = Pty::spawn(&ChildSpec::shell(script), 24, 80).unwrap();
        let ready = read_until(&pty, "ready\r\n", LIMIT);
        assert!(ready.contains("ready"), "got {ready:?}");
        pty.resize(30, 90).unwrap();
        let seen = read_until(&pty, "winch\r\n", LIMIT);
        assert!(seen.contains("winch\r\n"), "got {seen:?}");
    }

    #[test]
    fn kill_ends_the_whole_tree_and_wait_reports_the_signal() {
        let pty = Pty::spawn(&ChildSpec::shell("sleep 30 & echo $!; wait"), 24, 80).unwrap();
        let text = read_until(&pty, "\r\n", LIMIT);
        let background: i32 = text.trim().parse().unwrap();
        pty.kill().unwrap();
        let exit = pty.wait().unwrap();
        assert_eq!((exit.status, exit.signal), (None, Some(libc::SIGKILL)));
        assert!(
            gone_within(background, Duration::from_millis(150)),
            "background job {background} survived"
        );
        pty.kill().unwrap();
    }

    #[test]
    fn working_directory_environment_and_start_errors() {
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let spec = ChildSpec::shell("pwd; echo \"$ZC_PTY\"")
            .cwd(&dir)
            .env("ZC_PTY", "set");
        let all = read_to_end(&Pty::spawn(&spec, 24, 80).unwrap());
        assert_eq!(all, format!("{}\r\nset\r\n", dir.display()));
        let missing = Pty::spawn(&ChildSpec::new("zc-no-such-program"), 24, 80);
        assert!(
            matches!(missing, Err(RtError::Io(ref err)) if err.kind() == io::ErrorKind::NotFound)
        );
        let empty = Pty::spawn(&ChildSpec::default(), 24, 80);
        assert!(
            matches!(empty, Err(RtError::Io(ref err)) if err.kind() == io::ErrorKind::InvalidInput)
        );
    }

    #[test]
    fn read_timeout_waits_and_several_threads_share_one_pty() {
        let pty = Arc::new(Pty::spawn(&ChildSpec::new("cat"), 24, 80).unwrap());
        let mut buffer = [0u8; 64];
        let started = Instant::now();
        assert_eq!(
            pty.read_timeout(&mut buffer, Some(Duration::from_millis(40)))
                .unwrap(),
            None
        );
        assert!(started.elapsed() >= Duration::from_millis(39));
        let reader = {
            let pty = pty.clone();
            std::thread::spawn(move || read_until(&pty, "shared\r\nshared\r\n", LIMIT))
        };
        pty.write_all(b"shared\n").unwrap();
        assert!(reader.join().unwrap().contains("shared\r\nshared\r\n"));
        let waiters: Vec<_> = (0..3)
            .map(|_| {
                let pty = pty.clone();
                std::thread::spawn(move || pty.wait().unwrap())
            })
            .collect();
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(pty.try_wait().unwrap(), None);
        pty.write_all(&[0x04]).unwrap();
        for waiter in waiters {
            assert_eq!(
                waiter.join().unwrap(),
                ChildExit {
                    status: Some(0),
                    signal: None
                }
            );
        }
        assert!(pty.master_fd() >= 0);
    }

    #[test]
    fn dropping_the_pty_kills_the_child() {
        let pty = Pty::spawn(&ChildSpec::shell("echo $$; sleep 30"), 24, 80).unwrap();
        let text = read_until(&pty, "\r\n", LIMIT);
        let pid: i32 = text.trim().parse().unwrap();
        assert_eq!(pty.pid() as i32, pid);
        drop(pty);
        assert!(gone_within(pid, Duration::from_millis(150)));
    }
}
