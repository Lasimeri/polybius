//! Signals as data: the self-pipe trick.
//!
//! A signal handler may do almost nothing, so the handler installed here only writes the signal
//! number as one byte into a non-blocking pipe. A thread that owns a [`SignalPipe`] polls
//! [`SignalPipe::fd`] (with [`crate::poll::poll_fds`], next to its other descriptors) and calls
//! [`SignalPipe::drain`] to learn which signals arrived. That turns `SIGINT`, `SIGTERM`, `SIGHUP`
//! and `SIGWINCH` into ordinary events of an event loop.
//!
//! Several pipes may subscribe to the same signal (up to [`MAX_SUBSCRIBERS`]); each gets every
//! delivery. The disposition that was in place before the first subscription is restored when
//! the last pipe for that signal is dropped.
//!
//! Unix only (Linux and macOS); Windows is out of scope for the port for now.

use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

use libc::c_int;

use crate::error::{RtError, RtResult};
use crate::poll::{pipe_cloexec, set_nonblocking};

/// The signals a terminal program normally reacts to: interrupt, terminate, hang-up and window
/// resize.
pub const TERMINAL_SIGNALS: [c_int; 4] =
    [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGWINCH];

/// How many [`SignalPipe`]s can subscribe to one signal at the same time.
pub const MAX_SUBSCRIBERS: usize = 8;

/// Signal numbers 1 to 64 are supported (the range of Linux real-time signals).
const SIGNAL_COUNT: usize = 65;

const SLOT_COUNT: usize = SIGNAL_COUNT * MAX_SUBSCRIBERS;

/// Write ends of the subscribed pipes, `MAX_SUBSCRIBERS` slots per signal number; `-1` is free.
/// The handler reads this table, so it is a table of atomics and nothing else.
static WRITE_FDS: [AtomicI32; SLOT_COUNT] = [const { AtomicI32::new(-1) }; SLOT_COUNT];

/// Number of handler invocations currently running; [`SignalPipe`]'s `Drop` waits for zero
/// before it closes a descriptor, so the handler never writes to a closed (or reused) number.
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

struct Installed {
    signo: c_int,
    previous: libc::sigaction,
    subscribers: usize,
}

/// One entry per signal with at least one subscriber, with the disposition to restore.
static INSTALLED: Mutex<Vec<Installed>> = Mutex::new(Vec::new());

fn installed() -> std::sync::MutexGuard<'static, Vec<Installed>> {
    INSTALLED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(any(target_os = "linux", target_os = "emscripten"))]
fn errno_location() -> *mut c_int {
    // SAFETY: `__errno_location` takes no arguments and returns the calling thread's errno.
    unsafe { libc::__errno_location() }
}

#[cfg(target_os = "android")]
fn errno_location() -> *mut c_int {
    // SAFETY: `__errno` takes no arguments and returns the calling thread's errno.
    unsafe { libc::__errno() }
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
fn errno_location() -> *mut c_int {
    // SAFETY: `__error` takes no arguments and returns the calling thread's errno.
    unsafe { libc::__error() }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "emscripten",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd"
)))]
fn errno_location() -> *mut c_int {
    std::ptr::null_mut()
}

/// The handler: writes the signal number to every subscribed pipe. Everything it touches is an
/// atomic, a `write(2)` (async-signal-safe) or errno, which it saves and restores.
extern "C" fn on_signal(signo: c_int) {
    let slot = errno_location();
    // SAFETY: `slot` is this thread's errno location (or null, which is checked); reading it is
    // sound from a handler.
    let saved = if slot.is_null() { 0 } else { unsafe { *slot } };
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    if signo > 0 && (signo as usize) < SIGNAL_COUNT {
        let byte = signo as u8;
        let first = signo as usize * MAX_SUBSCRIBERS;
        for entry in &WRITE_FDS[first..first + MAX_SUBSCRIBERS] {
            let fd = entry.load(Ordering::SeqCst);
            if fd >= 0 {
                // SAFETY: `fd` was registered by a live `SignalPipe` that does not close it before
                // `IN_FLIGHT` is zero; the pointer is to one live byte. `write` is
                // async-signal-safe and the descriptor is non-blocking, so this never blocks.
                unsafe { libc::write(fd, (&raw const byte).cast(), 1) };
            }
        }
    }
    IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    if !slot.is_null() {
        // SAFETY: restores the errno value read above, on the same thread.
        unsafe { *slot = saved };
    }
}

fn os_error() -> RtError {
    RtError::Io(io::Error::last_os_error())
}

/// Installs `on_signal` for `signo` and returns the disposition it replaced.
fn install_handler(signo: c_int) -> RtResult<libc::sigaction> {
    // SAFETY: `sigaction` is a plain C struct for which the all-zero value is valid.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    let handler: extern "C" fn(c_int) = on_signal;
    action.sa_sigaction = handler as *const () as libc::sighandler_t;
    action.sa_flags = libc::SA_RESTART;
    // SAFETY: `sa_mask` is a valid, writable `sigset_t`.
    unsafe { libc::sigfillset(&mut action.sa_mask) };
    // SAFETY: as above, all-zero is a valid `sigaction`; it receives the old disposition.
    let mut previous: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers refer to live, initialised `sigaction` structs.
    if unsafe { libc::sigaction(signo, &action, &mut previous) } != 0 {
        return Err(os_error());
    }
    Ok(previous)
}

fn restore_handler(signo: c_int, previous: &libc::sigaction) {
    // SAFETY: `previous` is a live `sigaction` that an earlier call filled in; the old-action
    // pointer may be null.
    unsafe { libc::sigaction(signo, previous, std::ptr::null_mut()) };
}

/// Registers `fd` in a free slot of `signo` and installs the handler for the first subscriber.
fn subscribe(table: &mut Vec<Installed>, signo: c_int, fd: RawFd) -> RtResult<()> {
    let first = signo as usize * MAX_SUBSCRIBERS;
    let claimed = WRITE_FDS[first..first + MAX_SUBSCRIBERS]
        .iter()
        .any(|entry| {
            entry
                .compare_exchange(-1, fd, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        });
    if !claimed {
        return Err(RtError::Other(format!(
            "signal {signo}: more than {MAX_SUBSCRIBERS} subscribers"
        )));
    }
    if let Some(entry) = table.iter_mut().find(|entry| entry.signo == signo) {
        entry.subscribers += 1;
        return Ok(());
    }
    match install_handler(signo) {
        Ok(previous) => {
            table.push(Installed {
                signo,
                previous,
                subscribers: 1,
            });
            Ok(())
        }
        Err(err) => {
            release_slot(signo, fd);
            Err(err)
        }
    }
}

fn release_slot(signo: c_int, fd: RawFd) {
    let first = signo as usize * MAX_SUBSCRIBERS;
    for entry in &WRITE_FDS[first..first + MAX_SUBSCRIBERS] {
        if entry
            .compare_exchange(fd, -1, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            return;
        }
    }
}

/// Frees the slot of `fd` for `signo` and restores the old disposition after the last one.
fn unsubscribe(table: &mut Vec<Installed>, signo: c_int, fd: RawFd) {
    release_slot(signo, fd);
    if let Some(position) = table.iter().position(|entry| entry.signo == signo) {
        table[position].subscribers -= 1;
        if table[position].subscribers == 0 {
            let gone = table.swap_remove(position);
            restore_handler(signo, &gone.previous);
        }
    }
}

/// A subscription to a set of signals, readable as bytes on a pipe.
///
/// Dropping it unsubscribes; the previous handler is restored when no other pipe is subscribed
/// to the same signal.
#[derive(Debug)]
pub struct SignalPipe {
    read: OwnedFd,
    write: OwnedFd,
    signals: Vec<c_int>,
}

impl SignalPipe {
    /// Subscribes to `signals`. Handlers are installed with `SA_RESTART`, so interrupted system
    /// calls in other threads resume; code that waits uses [`crate::poll::poll_fds`] instead.
    ///
    /// Fails with `EINVAL` for a number outside 1 to 64 or for `SIGKILL` and `SIGSTOP`, which
    /// cannot be caught, and when [`MAX_SUBSCRIBERS`] pipes already listen to one of the signals.
    /// Nothing stays installed after a failure.
    pub fn install(signals: &[c_int]) -> RtResult<SignalPipe> {
        let mut unique: Vec<c_int> = Vec::with_capacity(signals.len());
        for &signo in signals {
            if signo < 1
                || signo as usize >= SIGNAL_COUNT
                || signo == libc::SIGKILL
                || signo == libc::SIGSTOP
            {
                return Err(RtError::Io(io::Error::from_raw_os_error(libc::EINVAL)));
            }
            if !unique.contains(&signo) {
                unique.push(signo);
            }
        }
        let (read, write) = pipe_cloexec()?;
        set_nonblocking(read.as_raw_fd(), true)?;
        set_nonblocking(write.as_raw_fd(), true)?;
        let fd = write.as_raw_fd();
        let mut table = installed();
        let mut done: Vec<c_int> = Vec::with_capacity(unique.len());
        for &signo in &unique {
            if let Err(err) = subscribe(&mut table, signo, fd) {
                for &earlier in &done {
                    unsubscribe(&mut table, earlier, fd);
                }
                return Err(err);
            }
            done.push(signo);
        }
        Ok(SignalPipe {
            read,
            write,
            signals: unique,
        })
    }

    /// The read end, to be polled for [`crate::poll::Interest::Read`].
    pub fn fd(&self) -> RawFd {
        self.read.as_raw_fd()
    }

    /// The signals this pipe is subscribed to.
    pub fn signals(&self) -> &[c_int] {
        &self.signals
    }

    /// Takes every notification that arrived since the last call, oldest first. One entry per
    /// delivery, so a signal that arrived three times appears three times; a notification that
    /// found the pipe full (64 KiB of unread numbers) is lost. Never blocks.
    pub fn drain(&self) -> Vec<c_int> {
        let mut arrived = Vec::new();
        let mut buffer = [0u8; 256];
        loop {
            // SAFETY: `buffer` is a live writable array of the length passed; the read end is a
            // valid open descriptor owned by `self`.
            let count = unsafe {
                libc::read(
                    self.read.as_raw_fd(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                )
            };
            if count > 0 {
                arrived.extend(
                    buffer[..count as usize]
                        .iter()
                        .map(|&byte| c_int::from(byte)),
                );
            } else if count < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            } else {
                return arrived;
            }
        }
    }
}

impl Drop for SignalPipe {
    fn drop(&mut self) {
        let fd = self.write.as_raw_fd();
        {
            let mut table = installed();
            for &signo in &self.signals {
                unsubscribe(&mut table, signo, fd);
            }
        }
        // A handler that loaded this descriptor before it was released may still be writing.
        while IN_FLIGHT.load(Ordering::SeqCst) != 0 {
            std::thread::yield_now();
        }
    }
}

/// Makes the process ignore `SIGPIPE`, so that writing to a closed pipe or socket returns
/// `EPIPE` instead of killing the process. Rust's runtime already does this for programs, and
/// the call is idempotent and cannot fail (`SIGPIPE` is a valid, catchable signal number); code
/// that is not started by Rust's runtime, such as a library loaded by another program, calls it
/// explicitly. Children are not affected: [`std::process::Command`] restores the default
/// disposition in them.
pub fn ignore_sigpipe() {
    // SAFETY: `signal` with `SIG_IGN` installs no handler code; it only changes a disposition.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
}

/// The conventional name of a signal number (`2` is `"SIGINT"`), or `None` for one the port does
/// not name. Used where the TypeScript code compares `NodeJS.Signals` strings.
pub fn signal_name(signo: c_int) -> Option<&'static str> {
    SIGNAL_NAMES
        .iter()
        .find(|(number, _)| *number == signo)
        .map(|(_, name)| *name)
}

/// The number of a signal name (`"SIGTERM"` is `15`), or `None` for an unknown name.
pub fn signal_number(name: &str) -> Option<c_int> {
    SIGNAL_NAMES
        .iter()
        .find(|(_, known)| *known == name)
        .map(|(number, _)| *number)
}

const SIGNAL_NAMES: [(c_int, &str); 24] = [
    (libc::SIGHUP, "SIGHUP"),
    (libc::SIGINT, "SIGINT"),
    (libc::SIGQUIT, "SIGQUIT"),
    (libc::SIGILL, "SIGILL"),
    (libc::SIGTRAP, "SIGTRAP"),
    (libc::SIGABRT, "SIGABRT"),
    (libc::SIGBUS, "SIGBUS"),
    (libc::SIGFPE, "SIGFPE"),
    (libc::SIGKILL, "SIGKILL"),
    (libc::SIGUSR1, "SIGUSR1"),
    (libc::SIGSEGV, "SIGSEGV"),
    (libc::SIGUSR2, "SIGUSR2"),
    (libc::SIGPIPE, "SIGPIPE"),
    (libc::SIGALRM, "SIGALRM"),
    (libc::SIGTERM, "SIGTERM"),
    (libc::SIGCHLD, "SIGCHLD"),
    (libc::SIGCONT, "SIGCONT"),
    (libc::SIGSTOP, "SIGSTOP"),
    (libc::SIGTSTP, "SIGTSTP"),
    (libc::SIGTTIN, "SIGTTIN"),
    (libc::SIGTTOU, "SIGTTOU"),
    (libc::SIGVTALRM, "SIGVTALRM"),
    (libc::SIGPROF, "SIGPROF"),
    (libc::SIGWINCH, "SIGWINCH"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::poll::{Interest, poll_fds};
    use std::time::Duration;

    fn raise(signo: c_int) {
        // SAFETY: `raise` delivers a signal to the calling thread; every signal raised by these
        // tests has a handler installed by a live `SignalPipe` at that moment.
        assert_eq!(unsafe { libc::raise(signo) }, 0);
    }

    fn disposition(signo: c_int) -> libc::sighandler_t {
        // SAFETY: all-zero is a valid `sigaction`; the call only reads the current disposition.
        let mut current: libc::sigaction = unsafe { std::mem::zeroed() };
        // SAFETY: the old-action pointer refers to a live `sigaction`; the new-action pointer is
        // null.
        assert_eq!(
            unsafe { libc::sigaction(signo, std::ptr::null(), &mut current) },
            0
        );
        current.sa_sigaction
    }

    #[test]
    fn a_raised_signal_arrives_as_a_byte_and_is_pollable() {
        let pipe = SignalPipe::install(&[libc::SIGUSR1]).unwrap();
        assert!(pipe.drain().is_empty());
        assert!(
            poll_fds(&[(pipe.fd(), Interest::Read)], Some(Duration::ZERO))
                .unwrap()
                .is_empty()
        );
        raise(libc::SIGUSR1);
        raise(libc::SIGUSR1);
        raise(libc::SIGUSR1);
        let ready = poll_fds(&[(pipe.fd(), Interest::Read)], Some(Duration::from_secs(5))).unwrap();
        assert_eq!(ready.len(), 1);
        assert_eq!(pipe.drain(), vec![libc::SIGUSR1; 3]);
        assert!(pipe.drain().is_empty());
        assert_eq!(pipe.signals(), &[libc::SIGUSR1]);
    }

    #[test]
    fn terminal_signals_arrive_in_order_with_their_numbers() {
        let pipe = SignalPipe::install(&TERMINAL_SIGNALS).unwrap();
        for signo in [
            libc::SIGWINCH,
            libc::SIGINT,
            libc::SIGHUP,
            libc::SIGTERM,
            libc::SIGWINCH,
        ] {
            raise(signo);
        }
        assert_eq!(
            pipe.drain(),
            vec![
                libc::SIGWINCH,
                libc::SIGINT,
                libc::SIGHUP,
                libc::SIGTERM,
                libc::SIGWINCH
            ]
        );
    }

    #[test]
    fn several_pipes_share_a_signal_and_the_old_disposition_returns_after_the_last() {
        let before = disposition(libc::SIGPROF);
        let first = SignalPipe::install(&[libc::SIGPROF]).unwrap();
        let second = SignalPipe::install(&[libc::SIGPROF, libc::SIGPROF]).unwrap();
        assert_eq!(second.signals(), &[libc::SIGPROF]);
        assert_ne!(disposition(libc::SIGPROF), before);
        raise(libc::SIGPROF);
        assert_eq!(first.drain(), vec![libc::SIGPROF]);
        assert_eq!(second.drain(), vec![libc::SIGPROF]);
        drop(first);
        raise(libc::SIGPROF);
        assert_eq!(second.drain(), vec![libc::SIGPROF]);
        assert_ne!(disposition(libc::SIGPROF), before);
        drop(second);
        assert_eq!(disposition(libc::SIGPROF), before);
    }

    #[test]
    fn uncatchable_and_out_of_range_signals_are_rejected_and_leave_nothing_installed() {
        for bad in [
            0,
            -3,
            libc::SIGKILL,
            libc::SIGSTOP,
            SIGNAL_COUNT as c_int,
            500,
        ] {
            match SignalPipe::install(&[libc::SIGUSR2, bad]) {
                Err(RtError::Io(err)) => {
                    assert_eq!(err.raw_os_error(), Some(libc::EINVAL), "signal {bad}")
                }
                other => panic!("signal {bad} accepted: {other:?}"),
            }
        }
        assert!(SignalPipe::install(&[]).unwrap().signals().is_empty());
    }

    #[test]
    fn the_subscriber_limit_is_enforced_and_a_failed_install_rolls_back() {
        let before = disposition(libc::SIGVTALRM);
        let pipes: Vec<SignalPipe> = (0..MAX_SUBSCRIBERS)
            .map(|_| SignalPipe::install(&[libc::SIGVTALRM]).unwrap())
            .collect();
        let refused = SignalPipe::install(&[libc::SIGVTALRM]);
        assert!(matches!(refused, Err(RtError::Other(_))));
        drop(pipes);
        assert_eq!(disposition(libc::SIGVTALRM), before);
    }

    #[test]
    fn handlers_keep_errno_and_names_round_trip() {
        // Each test of this module owns its signals: tests run in parallel in one process.
        let pipe = SignalPipe::install(&[libc::SIGALRM]).unwrap();
        let slot = errno_location();
        // SAFETY: `slot` is this thread's errno location, valid for the life of the thread.
        unsafe { *slot = libc::ERANGE };
        raise(libc::SIGALRM);
        // SAFETY: as above.
        assert_eq!(unsafe { *slot }, libc::ERANGE);
        assert_eq!(pipe.drain(), vec![libc::SIGALRM]);
        assert_eq!(signal_name(libc::SIGINT), Some("SIGINT"));
        assert_eq!(signal_number("SIGTERM"), Some(libc::SIGTERM));
        assert_eq!(signal_number("SIGNOPE"), None);
        assert_eq!(signal_name(0), None);
        for &(number, name) in &SIGNAL_NAMES {
            assert_eq!(signal_number(name), Some(number));
        }
    }

    #[test]
    fn sigpipe_is_ignored_afterwards() {
        ignore_sigpipe();
        ignore_sigpipe();
        assert_eq!(disposition(libc::SIGPIPE), libc::SIG_IGN);
    }
}
