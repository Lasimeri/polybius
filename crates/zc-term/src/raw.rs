//! Raw terminal mode and the terminal's private modes.
//!
//! [`RawMode::enter`] puts a terminal into raw mode (no echo, no line editing, no signal keys,
//! no flow control, one byte at a time) and remembers the previous settings. The program then
//! switches the private modes it needs on with the `set_*` methods: alternate screen, cursor
//! visibility, SGR mouse reporting (1000, 1002 or 1003, always with the SGR encoding 1006),
//! bracketed paste (2004), focus events (1004), the kitty keyboard protocol and synchronized
//! output (2026).
//!
//! Everything is undone, in reverse order, when the [`RawMode`] is dropped, and also by a panic
//! hook (installed on the first `enter`, chained to the previous hook) before the panic message
//! is printed, so that the message lands on the normal screen and the shell gets a sane
//! terminal back.
//!
//! The state of every active `RawMode` (descriptors, saved termios, enabled modes) lives in one
//! process-wide list, which is what lets the panic hook restore terminals it has no handle to.
//!
//! Signals. While a raw mode that asked for it is active (the default; see
//! [`RawMode::enter_split_with`]), a guard thread watches `SIGINT`, `SIGTERM`, `SIGHUP`,
//! `SIGTSTP` and `SIGCONT` through `zc_rt::signal` self-pipes. The only code that runs in signal
//! context is `zc_rt`'s handler, which writes one byte to a pipe (async-signal-safe); everything
//! else runs on the guard thread:
//! - `SIGINT`, `SIGTERM`, `SIGHUP`: the guard drops its pipe (the disposition from before the
//!   guard returns), and if that disposition is the default one it restores every active raw
//!   mode, unblocks the signal in its thread and raises it again, so the process ends by that
//!   signal exactly as it would have without the guard.
//! - `SIGTSTP` (`kill -TSTP`; Ctrl+Z is a key in raw mode, see [`suspend`]): the terminals are
//!   restored, the signal is raised again with the default disposition (the process stops), and
//!   when the process continues, raw mode and the enabled modes are set again and a repaint is
//!   requested.
//! - `SIGCONT` (also after `SIGSTOP`, which cannot be caught): a repaint is requested.
//!
//! A repaint request increments [`resume_count`] and sends `SIGWINCH` to the process, which wakes
//! [`crate::term::Terminal::poll_event`]. Coexistence with the program's own handling: a signal
//! is only taken when its disposition is the default one when the guard starts (so `nohup`'s
//! ignored `SIGHUP` and handlers installed before the terminal was opened are left alone), and a
//! signal the program also subscribed to with `zc_rt::signal` later is not acted on (after the
//! guard drops its pipe the disposition is not the default one). A program that installs its own
//! `sigaction` handlers after opening the terminal opts out with `restore_on_signals: false`
//! (the guard would otherwise put the old disposition back when it stops). The guard stops when
//! the last raw mode that asked for it is restored.

use std::io;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, TryLockError};

use libc::c_int;
use zc_rt::error::RtError;
use zc_rt::poll::{Interest, Waker, poll_fds};
use zc_rt::registry;
use zc_rt::signal::SignalPipe;

/// The escape sequences this module and the terminal use; kept in one place so that the setup,
/// the restore path and the tests agree.
pub mod seq {
    /// Switch to the alternate screen (saves the cursor and clears the alternate screen).
    pub const ALT_SCREEN_ON: &[u8] = b"\x1b[?1049h";
    /// Return to the normal screen.
    pub const ALT_SCREEN_OFF: &[u8] = b"\x1b[?1049l";
    /// Hide the text cursor.
    pub const CURSOR_HIDE: &[u8] = b"\x1b[?25l";
    /// Show the text cursor.
    pub const CURSOR_SHOW: &[u8] = b"\x1b[?25h";
    /// Reset every SGR attribute.
    pub const SGR_RESET: &[u8] = b"\x1b[0m";
    /// Report button presses and releases.
    pub const MOUSE_CLICK_ON: &[u8] = b"\x1b[?1000h";
    /// Report presses, releases and motion while a button is held.
    pub const MOUSE_DRAG_ON: &[u8] = b"\x1b[?1002h";
    /// Report presses, releases and all motion.
    pub const MOUSE_MOTION_ON: &[u8] = b"\x1b[?1003h";
    /// The SGR mouse encoding (`ESC [ < b ; x ; y M`), no coordinate limit.
    pub const MOUSE_SGR_ON: &[u8] = b"\x1b[?1006h";
    /// Every mouse reporting mode and the SGR encoding off.
    pub const MOUSE_OFF: &[u8] = b"\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[?1006l";
    /// Bracketed paste on.
    pub const PASTE_ON: &[u8] = b"\x1b[?2004h";
    /// Bracketed paste off.
    pub const PASTE_OFF: &[u8] = b"\x1b[?2004l";
    /// Focus in and out reports on.
    pub const FOCUS_ON: &[u8] = b"\x1b[?1004h";
    /// Focus in and out reports off.
    pub const FOCUS_OFF: &[u8] = b"\x1b[?1004l";
    /// Push kitty keyboard flags 1 (disambiguate escape codes) onto the terminal's stack.
    pub const KITTY_PUSH: &[u8] = b"\x1b[>1u";
    /// Pop one entry from the kitty keyboard flag stack.
    pub const KITTY_POP: &[u8] = b"\x1b[<u";
    /// Begin synchronized output: the terminal holds back drawing until the end marker.
    pub const SYNC_BEGIN: &[u8] = b"\x1b[?2026h";
    /// End synchronized output.
    pub const SYNC_END: &[u8] = b"\x1b[?2026l";
}

/// Which mouse events the terminal reports (always in the SGR encoding).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseMode {
    /// No mouse reporting.
    Off,
    /// Presses, releases and the wheel (mode 1000).
    Click,
    /// Plus motion while a button is held (mode 1002).
    Drag,
    /// Plus all motion without a button (mode 1003).
    #[default]
    Motion,
}

const ALT_SCREEN: u16 = 1;
const CURSOR_HIDDEN: u16 = 1 << 1;
const MOUSE: u16 = 1 << 2;
const PASTE: u16 = 1 << 3;
const FOCUS: u16 = 1 << 4;
const KITTY: u16 = 1 << 5;
const SYNC: u16 = 1 << 6;

/// One active raw mode: what to undo (and what to set again after a suspension).
#[derive(Clone, Copy)]
struct Entry {
    id: u64,
    in_fd: RawFd,
    out_fd: RawFd,
    termios: libc::termios,
    modes: u16,
    mouse: MouseMode,
    on_signals: bool,
}

static ACTIVE: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static HOOK: Once = Once::new();

/// The signals the guard thread watches.
const GUARDED: [c_int; 5] = [
    libc::SIGINT,
    libc::SIGTERM,
    libc::SIGHUP,
    libc::SIGTSTP,
    libc::SIGCONT,
];

/// How many times the process continued after a stop (see [`resume_count`]).
static RESUMES: AtomicU64 = AtomicU64::new(0);

/// The running guard thread and the waker that stops it.
struct Guard {
    waker: Arc<Waker>,
    handle: registry::Handle<()>,
}

static GUARD: Mutex<Option<Guard>> = Mutex::new(None);

fn lock_active() -> MutexGuard<'static, Vec<Entry>> {
    ACTIVE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_guard() -> MutexGuard<'static, Option<Guard>> {
    GUARD
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The bytes that switch the recorded `modes` on again after a suspension, in the order a
/// terminal is set up (synchronized output is per frame and stays off).
fn enable_bytes(modes: u16, mouse: MouseMode) -> Vec<u8> {
    let mut out = Vec::new();
    if modes & ALT_SCREEN != 0 {
        out.extend_from_slice(seq::ALT_SCREEN_ON);
    }
    if modes & CURSOR_HIDDEN != 0 {
        out.extend_from_slice(seq::CURSOR_HIDE);
    }
    if modes & MOUSE != 0 && mouse != MouseMode::Off {
        out.extend_from_slice(seq::MOUSE_OFF);
        out.extend_from_slice(match mouse {
            MouseMode::Click => seq::MOUSE_CLICK_ON,
            MouseMode::Drag => seq::MOUSE_DRAG_ON,
            MouseMode::Motion | MouseMode::Off => seq::MOUSE_MOTION_ON,
        });
        out.extend_from_slice(seq::MOUSE_SGR_ON);
    }
    for (flag, on) in [
        (PASTE, seq::PASTE_ON),
        (FOCUS, seq::FOCUS_ON),
        (KITTY, seq::KITTY_PUSH),
    ] {
        if modes & flag != 0 {
            out.extend_from_slice(on);
        }
    }
    out
}

/// True when `signo` has its default disposition right now. It only asks: nothing is changed.
/// Public for a caller that claims a signal before a raw mode is entered, so that the guard of
/// this file then leaves that signal alone.
pub fn is_default(signo: c_int) -> bool {
    // SAFETY: `sigaction` is a plain C struct for which the all-zero value is valid.
    let mut current: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: a null new action only queries; `current` is a live struct the call fills in.
    let rc = unsafe { libc::sigaction(signo, std::ptr::null(), &mut current) };
    rc == 0 && current.sa_sigaction == libc::SIG_DFL
}

/// A self-pipe for `signo` when nobody else handles or ignores it.
fn claim(signo: c_int) -> Option<SignalPipe> {
    if is_default(signo) {
        SignalPipe::install(&[signo]).ok()
    } else {
        None
    }
}

/// Unblocks `signo` in the calling thread and raises it there.
fn raise_unblocked(signo: c_int) {
    // SAFETY: `sigset_t` is plain data; `sigemptyset` and `sigaddset` initialise and modify the
    // live set; `pthread_sigmask` changes only this thread's mask (the old mask is not wanted);
    // `raise` sends `signo` to this thread.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, signo);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
        libc::raise(signo);
    }
}

/// Counts a continuation and wakes the terminal's event wait with `SIGWINCH` (crate-visible so
/// that the terminal's tests can play a resume without stopping the test process).
pub(crate) fn mark_resumed() {
    RESUMES.fetch_add(1, Ordering::SeqCst);
    // SAFETY: `kill` takes two integers; the target is this process, the signal `SIGWINCH`,
    // whose default action is to be ignored.
    unsafe { libc::kill(libc::getpid(), libc::SIGWINCH) };
}

/// Restores and unregisters every active raw mode, newest first (before the process ends).
fn restore_for_exit() {
    let entries = std::mem::take(&mut *lock_active());
    for entry in entries.iter().rev() {
        restore_entry(entry);
    }
}

/// Restores every active terminal, stops the process with `SIGTSTP` (default disposition) and,
/// once it continues, puts the terminals that are still registered back into raw mode with
/// their modes, then requests a repaint.
fn suspend_and_resume() {
    let entries: Vec<Entry> = lock_active().clone();
    let mut raw_settings = Vec::with_capacity(entries.len());
    for entry in entries.iter().rev() {
        // SAFETY: zeroed termios is a valid value; `tcgetattr` fills it in (on failure the
        // zeroed value is never applied: see the check below).
        let mut current: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: `current` is a live termios the call writes into.
        let ok = unsafe { libc::tcgetattr(entry.in_fd, &mut current) } == 0;
        raw_settings.push((entry.id, ok.then_some(current)));
        restore_entry(entry);
    }
    raise_unblocked(libc::SIGTSTP);
    let still: Vec<u64> = lock_active().iter().map(|entry| entry.id).collect();
    for entry in &entries {
        let raw = raw_settings
            .iter()
            .find(|(id, _)| *id == entry.id)
            .and_then(|(_, raw)| *raw);
        if let (true, Some(raw)) = (still.contains(&entry.id), raw) {
            // SAFETY: `raw` is the fully initialised termios read before the stop.
            unsafe { libc::tcsetattr(entry.in_fd, libc::TCSANOW, &raw) };
            write_best_effort(entry.out_fd, &enable_bytes(entry.modes, entry.mouse));
        }
    }
    mark_resumed();
}

/// The guard thread: waits for the guarded signals and for the stop waker.
fn guard_loop(waker: &Waker, mut pipes: Vec<(c_int, SignalPipe)>) {
    loop {
        let mut fds = Vec::with_capacity(pipes.len() + 1);
        fds.push((waker.fd(), Interest::Read));
        fds.extend(pipes.iter().map(|(_, pipe)| (pipe.fd(), Interest::Read)));
        let Ok(ready) = poll_fds(&fds, None) else {
            return;
        };
        if ready.iter().any(|entry| entry.index == 0) {
            return;
        }
        let mut fired: Vec<usize> = ready.iter().map(|entry| entry.index - 1).collect();
        fired.sort_unstable();
        for at in fired.into_iter().rev() {
            let signo = pipes[at].0;
            pipes[at].1.drain();
            if signo == libc::SIGCONT {
                mark_resumed();
                continue;
            }
            // Dropping the pipe brings back the disposition from before the guard.
            drop(pipes.remove(at));
            if !is_default(signo) {
                continue;
            }
            if signo == libc::SIGTSTP {
                suspend_and_resume();
                if let Some(pipe) = claim(signo) {
                    pipes.push((signo, pipe));
                }
            } else {
                restore_for_exit();
                raise_unblocked(signo);
            }
        }
    }
}

/// Starts the guard thread unless it runs. The signals are claimed here, before the first raw
/// mode returns, so no signal falls between entering raw mode and the guard watching.
fn ensure_guard() {
    let mut guard = lock_guard();
    if guard.is_some() {
        return;
    }
    let pipes: Vec<(c_int, SignalPipe)> = GUARDED
        .iter()
        .filter_map(|&signo| claim(signo).map(|pipe| (signo, pipe)))
        .collect();
    if pipes.is_empty() {
        return;
    }
    let Ok(waker) = Waker::new() else {
        return;
    };
    let waker = Arc::new(waker);
    let thread_waker = Arc::clone(&waker);
    let handle = registry::spawn("zc-term-signals", move || guard_loop(&thread_waker, pipes));
    *guard = Some(Guard { waker, handle });
}

/// Stops the guard thread when no active raw mode wants it. The guard lock is held until the
/// thread has ended, so a guard started next finds the default dispositions again.
fn stop_guard_if_unused() {
    let mut guard = lock_guard();
    if lock_active().iter().any(|entry| entry.on_signals) {
        return;
    }
    if let Some(Guard { waker, handle }) = guard.take() {
        waker.wake();
        let _ = handle.join();
    }
}

/// How many times the process continued after a stop while a guard was running (`SIGTSTP`
/// handled by the guard, [`suspend`], or `SIGCONT`). A change means the screen needs a repaint.
pub fn resume_count() -> u64 {
    RESUMES.load(Ordering::SeqCst)
}

/// Suspends the process the way Ctrl+Z does in a cooked terminal (in raw mode Ctrl+Z is a key):
/// the terminals are restored, the process stops, and when it continues raw mode and the modes
/// come back and [`resume_count`] changes. When the guard thread watches `SIGTSTP` it does the
/// work (this returns at once); when `SIGTSTP` has its default disposition and no guard, the
/// calling thread does it; when the program handles or ignores `SIGTSTP`, the signal is raised
/// and the program's choice applies.
pub fn suspend() {
    if is_default(libc::SIGTSTP) {
        suspend_and_resume();
    } else {
        // SAFETY: `raise` sends `SIGTSTP` to this thread; its handler (if any) is the
        // async-signal-safe `zc_rt` one or the program's own.
        unsafe { libc::raise(libc::SIGTSTP) };
    }
}

/// The bytes that undo the enabled `modes`, in reverse order of enabling.
fn restore_bytes(modes: u16) -> Vec<u8> {
    let mut out = Vec::new();
    for (flag, off) in [
        (SYNC, seq::SYNC_END),
        (KITTY, seq::KITTY_POP),
        (FOCUS, seq::FOCUS_OFF),
        (PASTE, seq::PASTE_OFF),
        (MOUSE, seq::MOUSE_OFF),
    ] {
        if modes & flag != 0 {
            out.extend_from_slice(off);
        }
    }
    out.extend_from_slice(seq::CURSOR_SHOW);
    out.extend_from_slice(seq::SGR_RESET);
    if modes & ALT_SCREEN != 0 {
        out.extend_from_slice(seq::ALT_SCREEN_OFF);
    }
    out
}

/// Writes as much of `bytes` as the descriptor takes right now, ignoring every error. For the
/// panic hook and `Drop`, which must not block or fail.
fn write_best_effort(fd: RawFd, mut bytes: &[u8]) {
    while !bytes.is_empty() {
        // SAFETY: `bytes` is a live slice; the pointer and length passed describe exactly it.
        let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
        if n > 0 {
            bytes = &bytes[n as usize..];
        } else if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            continue;
        } else {
            return;
        }
    }
}

/// Undoes one entry: modes first, then the termios settings.
fn restore_entry(entry: &Entry) {
    write_best_effort(entry.out_fd, &restore_bytes(entry.modes));
    // SAFETY: `termios` is a fully initialised struct that `tcgetattr` filled in `enter`; the
    // call only reads it. The descriptor may be closed by now, in which case it fails harmlessly.
    unsafe {
        libc::tcsetattr(entry.in_fd, libc::TCSAFLUSH, &entry.termios);
    }
}

/// Restores and unregisters the active entries `select` accepts, newest first. Never blocks
/// for long: the list is locked with `try_lock`, retried for up to 100 ms (another thread holds
/// it only for a few instructions); when it stays locked (the panicking thread itself holds
/// it), nothing is restored.
fn restore_selected(select: impl Fn(&Entry) -> bool) {
    let mut attempts = 0;
    let mut entries = loop {
        match ACTIVE.try_lock() {
            Ok(guard) => break guard,
            Err(TryLockError::Poisoned(poisoned)) => break poisoned.into_inner(),
            Err(TryLockError::WouldBlock) if attempts < 100 => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Err(TryLockError::WouldBlock) => return,
        }
    };
    let mut at = entries.len();
    while at > 0 {
        at -= 1;
        if select(&entries[at]) {
            let entry = entries.remove(at);
            restore_entry(&entry);
        }
    }
}

fn install_panic_hook() {
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_selected(|_| true);
            previous(info);
        }));
    });
}

fn rt_to_io(error: RtError) -> io::Error {
    match error {
        RtError::Io(error) => error,
        other => io::Error::other(other.to_string()),
    }
}

/// Writes all of `bytes` to `fd`, retrying on `EINTR` and waiting when the descriptor is
/// non-blocking and full.
pub fn write_all_fd(fd: RawFd, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        // SAFETY: `bytes` is a live slice; the pointer and length passed describe exactly it.
        let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
        if n > 0 {
            bytes = &bytes[n as usize..];
            continue;
        }
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        let error = io::Error::last_os_error();
        match error.kind() {
            io::ErrorKind::Interrupted => {}
            io::ErrorKind::WouldBlock => {
                poll_fds(&[(fd, Interest::Write)], None).map_err(rt_to_io)?;
            }
            _ => return Err(error),
        }
    }
    Ok(())
}

/// One `read(2)` into `buf`, retrying on `EINTR`. `Ok(0)` is end of file; a non-blocking
/// descriptor without data is `Err(WouldBlock)`.
pub fn read_fd(fd: RawFd, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        // SAFETY: `buf` is a live, exclusively borrowed slice; the pointer and length passed
        // describe exactly it and `read` writes at most that many bytes.
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n >= 0 {
            return Ok(n as usize);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// A terminal in raw mode. Dropping it restores the terminal.
#[derive(Debug)]
pub struct RawMode {
    id: u64,
    in_fd: RawFd,
    out_fd: RawFd,
}

impl RawMode {
    /// Raw mode for the terminal `fd`, which is used for input, output and the settings.
    pub fn enter(fd: RawFd) -> io::Result<RawMode> {
        RawMode::enter_split(fd, fd)
    }

    /// Raw mode for a terminal read from `in_fd` and written to `out_fd` (stdin and stdout of a
    /// process whose terminal is not `/dev/tty`). The settings change on `in_fd`.
    ///
    /// Fails with `ENOTTY` when `in_fd` is not a terminal. The termios output flags stay on
    /// (`OPOST`, `ONLCR`) so that text printed by other code does not stair-step. The signal
    /// guard covers this terminal (see the module notes).
    pub fn enter_split(in_fd: RawFd, out_fd: RawFd) -> io::Result<RawMode> {
        RawMode::enter_split_with(in_fd, out_fd, true)
    }

    /// [`RawMode::enter_split`] with a choice: `restore_on_signals: false` keeps the signal guard
    /// out of this terminal's way (for programs that handle `SIGINT`, `SIGTERM`, `SIGHUP` and
    /// `SIGTSTP` themselves); drop and the panic hook still restore it.
    pub fn enter_split_with(
        in_fd: RawFd,
        out_fd: RawFd,
        restore_on_signals: bool,
    ) -> io::Result<RawMode> {
        // SAFETY: `termios` is plain data and the all-zero value is a valid (if meaningless)
        // instance; `tcgetattr` then fills it in.
        let mut original: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: `original` is a live termios the call writes into.
        if unsafe { libc::tcgetattr(in_fd, &mut original) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut raw = original;
        // SAFETY: `raw` is a live, initialised termios the call modifies in place.
        unsafe { libc::cfmakeraw(&mut raw) };
        raw.c_oflag |= libc::OPOST | libc::ONLCR;
        raw.c_cc[libc::VMIN] = 1;
        raw.c_cc[libc::VTIME] = 0;
        install_panic_hook();
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        lock_active().push(Entry {
            id,
            in_fd,
            out_fd,
            termios: original,
            modes: 0,
            mouse: MouseMode::Off,
            on_signals: restore_on_signals,
        });
        if restore_on_signals {
            ensure_guard();
        }
        // SAFETY: `raw` is a fully initialised termios the call only reads.
        if unsafe { libc::tcsetattr(in_fd, libc::TCSANOW, &raw) } != 0 {
            let error = io::Error::last_os_error();
            lock_active().retain(|entry| entry.id != id);
            stop_guard_if_unused();
            return Err(error);
        }
        Ok(RawMode { id, in_fd, out_fd })
    }

    /// The descriptor input is read from.
    pub fn input_fd(&self) -> RawFd {
        self.in_fd
    }

    /// The descriptor output is written to.
    pub fn output_fd(&self) -> RawFd {
        self.out_fd
    }

    /// Writes bytes to the terminal.
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        write_all_fd(self.out_fd, bytes)
    }

    fn update_modes(&self, flag: u16, on: bool) {
        for entry in lock_active().iter_mut().filter(|entry| entry.id == self.id) {
            if on {
                entry.modes |= flag;
            } else {
                entry.modes &= !flag;
            }
        }
    }

    /// Records the mode before an enabling write (a panic in between still restores it) and
    /// after a disabling write.
    fn toggle(&mut self, flag: u16, on: bool, enable: &[u8], disable: &[u8]) -> io::Result<()> {
        if on {
            self.update_modes(flag, true);
            self.write(enable)
        } else {
            let result = self.write(disable);
            self.update_modes(flag, false);
            result
        }
    }

    /// Enters or leaves the alternate screen.
    pub fn set_alt_screen(&mut self, on: bool) -> io::Result<()> {
        self.toggle(ALT_SCREEN, on, seq::ALT_SCREEN_ON, seq::ALT_SCREEN_OFF)
    }

    /// Shows or hides the text cursor.
    pub fn set_cursor_visible(&mut self, visible: bool) -> io::Result<()> {
        // The "hidden" flag is only bookkeeping: the restore path shows the cursor always.
        self.update_modes(CURSOR_HIDDEN, !visible);
        self.write(if visible {
            seq::CURSOR_SHOW
        } else {
            seq::CURSOR_HIDE
        })
    }

    /// Selects the mouse reporting level (SGR encoding). `MouseMode::Off` switches it off.
    pub fn set_mouse(&mut self, mode: MouseMode) -> io::Result<()> {
        let mut bytes = seq::MOUSE_OFF.to_vec();
        match mode {
            MouseMode::Off => {}
            MouseMode::Click => bytes.extend_from_slice(seq::MOUSE_CLICK_ON),
            MouseMode::Drag => bytes.extend_from_slice(seq::MOUSE_DRAG_ON),
            MouseMode::Motion => bytes.extend_from_slice(seq::MOUSE_MOTION_ON),
        }
        if mode != MouseMode::Off {
            bytes.extend_from_slice(seq::MOUSE_SGR_ON);
        }
        self.update_modes(MOUSE, true);
        let result = self.write(&bytes);
        self.update_modes(MOUSE, mode != MouseMode::Off);
        for entry in lock_active().iter_mut().filter(|entry| entry.id == self.id) {
            entry.mouse = mode;
        }
        result
    }

    /// Enables or disables bracketed paste.
    pub fn set_bracketed_paste(&mut self, on: bool) -> io::Result<()> {
        self.toggle(PASTE, on, seq::PASTE_ON, seq::PASTE_OFF)
    }

    /// Enables or disables focus in and out reports.
    pub fn set_focus_events(&mut self, on: bool) -> io::Result<()> {
        self.toggle(FOCUS, on, seq::FOCUS_ON, seq::FOCUS_OFF)
    }

    /// Pushes (`true`) or pops (`false`) the kitty keyboard protocol flags. Terminals that do not
    /// know the protocol ignore both sequences.
    pub fn set_kitty_keyboard(&mut self, on: bool) -> io::Result<()> {
        self.toggle(KITTY, on, seq::KITTY_PUSH, seq::KITTY_POP)
    }

    /// Begins or ends synchronized output (mode 2026). A frame is wrapped in a begin and an end
    /// so that the terminal draws it in one go.
    pub fn set_sync_output(&mut self, on: bool) -> io::Result<()> {
        self.toggle(SYNC, on, seq::SYNC_BEGIN, seq::SYNC_END)
    }

    /// The modes currently enabled, as `(alt screen, cursor hidden, mouse, paste, focus, kitty,
    /// sync)`. Mostly for tests and diagnostics.
    pub fn enabled(&self) -> [bool; 7] {
        let modes = lock_active()
            .iter()
            .find(|entry| entry.id == self.id)
            .map_or(0, |entry| entry.modes);
        [ALT_SCREEN, CURSOR_HIDDEN, MOUSE, PASTE, FOCUS, KITTY, SYNC].map(|flag| modes & flag != 0)
    }

    /// Restores the terminal now (also done on drop). Idempotent.
    pub fn restore(&mut self) {
        let entry = {
            let mut active = lock_active();
            active
                .iter()
                .position(|entry| entry.id == self.id)
                .map(|at| active.remove(at))
        };
        if let Some(entry) = entry {
            restore_entry(&entry);
            if entry.on_signals {
                stop_guard_if_unused();
            }
        }
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Pseudo-terminal helpers shared by the tests of this crate. A pty needs no real terminal.
#[cfg(test)]
pub(crate) mod testpty {
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::time::{Duration, Instant};

    use zc_rt::poll::{Interest, poll_fds};

    use super::read_fd;

    /// Holds the lock that serializes the tests which open a whole `Terminal`.
    pub(crate) fn serial() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A pty pair: the master plays the terminal emulator, the slave is the program's terminal.
    pub(crate) struct Pty {
        pub master: OwnedFd,
        pub slave: OwnedFd,
    }

    impl Pty {
        /// Opens a pair, or `None` when the system offers no ptys (the tests then skip).
        pub(crate) fn open() -> Option<Pty> {
            // SAFETY: plain libc calls on descriptors this function creates and owns; every
            // failure path returns before the descriptor is used, and the descriptors are wrapped
            // in `OwnedFd` as soon as they exist so they are closed.
            unsafe {
                let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC);
                if master < 0 {
                    return None;
                }
                let master = OwnedFd::from_raw_fd(master);
                if libc::grantpt(master.as_raw_fd()) != 0 || libc::unlockpt(master.as_raw_fd()) != 0
                {
                    return None;
                }
                let mut name = [0 as libc::c_char; 128];
                if libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()) != 0 {
                    return None;
                }
                let slave = libc::open(
                    name.as_ptr(),
                    libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
                );
                if slave < 0 {
                    return None;
                }
                let slave = OwnedFd::from_raw_fd(slave);
                let flags = libc::fcntl(master.as_raw_fd(), libc::F_GETFL);
                libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
                Some(Pty { master, slave })
            }
        }

        pub(crate) fn slave_fd(&self) -> RawFd {
            self.slave.as_raw_fd()
        }

        /// Sets the window size of the pty (what `TIOCGWINSZ` on the slave then reports).
        pub(crate) fn set_size(&self, cols: u16, rows: u16) {
            let size = libc::winsize {
                ws_row: rows,
                ws_col: cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            // SAFETY: `size` is a live winsize the call only reads; the descriptor is open.
            let rc = unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &size) };
            assert_eq!(rc, 0, "TIOCSWINSZ failed: {}", io::Error::last_os_error());
        }

        /// Writes to the master: the program on the slave reads it as typed input.
        pub(crate) fn type_bytes(&self, bytes: &[u8]) {
            super::write_all_fd(self.master.as_raw_fd(), bytes).expect("write to the pty master");
        }

        /// Everything the program has written to the slave so far. The data of a pty reaches the
        /// master a little after the write returns, by an amount that grows on a loaded machine,
        /// so no timeout can tell "nothing more" from "not here yet". Instead a marker is written
        /// to the slave after the program's output; the pty keeps bytes in order, so everything
        /// before the marker has arrived once the marker has. `wait` is only a lower bound for
        /// the ceiling (at least 5 s) at which a lost marker is given up.
        pub(crate) fn output(&self, wait: Duration) -> Vec<u8> {
            const MARK: &[u8] = b"\x00zc-sync\x00";
            super::write_all_fd(self.slave.as_raw_fd(), MARK).expect("write the marker");
            let deadline = Instant::now() + wait.max(Duration::from_secs(5));
            let mut out = Vec::new();
            while !out.ends_with(MARK) {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return out;
                }
                let ready = poll_fds(&[(self.master.as_raw_fd(), Interest::Read)], Some(left))
                    .expect("poll the pty master");
                if ready.is_empty() {
                    return out;
                }
                let mut buf = [0u8; 4096];
                match read_fd(self.master.as_raw_fd(), &mut buf) {
                    Ok(0) => return out,
                    Ok(n) => out.extend_from_slice(&buf[..n]),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                    Err(error) => panic!("read the pty master: {error}"),
                }
            }
            out.truncate(out.len() - MARK.len());
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testpty::Pty;
    use super::*;
    use std::time::Duration;

    fn flags(fd: RawFd) -> (libc::tcflag_t, libc::tcflag_t, libc::tcflag_t, u8, u8) {
        // SAFETY: zeroed termios is a valid value; tcgetattr fills it in.
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: `t` is a live termios the call writes into.
        assert_eq!(unsafe { libc::tcgetattr(fd, &mut t) }, 0);
        (
            t.c_iflag,
            t.c_oflag,
            t.c_lflag,
            t.c_cc[libc::VMIN],
            t.c_cc[libc::VTIME],
        )
    }

    #[test]
    fn restore_bytes_undo_in_reverse_order() {
        assert_eq!(restore_bytes(0), b"\x1b[?25h\x1b[0m");
        let all = restore_bytes(ALT_SCREEN | MOUSE | PASTE | FOCUS | KITTY | SYNC);
        let text = String::from_utf8_lossy(&all).to_string();
        let at = |needle: &str| {
            text.find(needle)
                .unwrap_or_else(|| panic!("{needle:?} missing"))
        };
        assert!(at("?2026l") < at("\x1b[<u"));
        assert!(at("\x1b[<u") < at("?1004l"));
        assert!(at("?1004l") < at("?2004l"));
        assert!(at("?2004l") < at("?1003l"));
        assert!(at("?1003l") < at("?25h"));
        assert!(at("?25h") < at("?1049l"));
        assert!(text.contains("?1006l"));
        assert!(text.ends_with("\x1b[?1049l"));
    }

    #[test]
    fn raw_mode_changes_and_restores_the_settings() {
        let Some(pty) = Pty::open() else { return };
        let fd = pty.slave_fd();
        let before = flags(fd);
        assert_ne!(before.2 & libc::ICANON, 0, "a fresh pty is canonical");
        let mut raw = RawMode::enter(fd).expect("enter raw mode");
        let during = flags(fd);
        assert_eq!(
            during.2 & (libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN),
            0
        );
        assert_eq!(during.0 & (libc::IXON | libc::ICRNL | libc::INLCR), 0);
        assert_ne!(during.1 & libc::OPOST, 0);
        assert_eq!((during.3, during.4), (1, 0));
        assert_eq!(raw.input_fd(), fd);
        raw.restore();
        assert_eq!(flags(fd), before);
        // Restoring twice is harmless, and so is dropping afterwards.
        raw.restore();
        drop(raw);
        assert_eq!(flags(fd), before);
    }

    #[test]
    fn drop_restores_the_settings() {
        let Some(pty) = Pty::open() else { return };
        let fd = pty.slave_fd();
        let before = flags(fd);
        drop(RawMode::enter(fd).expect("enter raw mode"));
        assert_eq!(flags(fd), before);
    }

    #[test]
    fn enter_fails_on_something_that_is_not_a_terminal() {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: `fds` is a live array of two ints, as `pipe` requires.
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let error = RawMode::enter(fds[0]).expect_err("a pipe is not a terminal");
        assert_eq!(error.raw_os_error(), Some(libc::ENOTTY));
        assert!(lock_active().iter().all(|entry| entry.in_fd != fds[0]));
        // SAFETY: both descriptors were opened above and are closed once.
        unsafe {
            libc::close(fds[0]);
            libc::close(fds[1]);
        }
    }

    #[test]
    fn modes_are_written_in_order_and_undone_on_drop() {
        let Some(pty) = Pty::open() else { return };
        let mut raw = RawMode::enter(pty.slave_fd()).expect("enter raw mode");
        raw.set_alt_screen(true).expect("alt screen");
        raw.set_cursor_visible(false).expect("hide cursor");
        raw.set_mouse(MouseMode::Motion).expect("mouse");
        raw.set_bracketed_paste(true).expect("paste");
        raw.set_focus_events(true).expect("focus");
        raw.set_kitty_keyboard(true).expect("kitty");
        raw.set_sync_output(true).expect("sync");
        assert_eq!(raw.enabled(), [true; 7]);
        let setup = pty.output(Duration::from_millis(150));
        let expected = [
            seq::ALT_SCREEN_ON,
            seq::CURSOR_HIDE,
            seq::MOUSE_OFF,
            seq::MOUSE_MOTION_ON,
            seq::MOUSE_SGR_ON,
            seq::PASTE_ON,
            seq::FOCUS_ON,
            seq::KITTY_PUSH,
            seq::SYNC_BEGIN,
        ]
        .concat();
        assert_eq!(setup, expected);
        raw.set_sync_output(false).expect("sync off");
        raw.set_mouse(MouseMode::Off).expect("mouse off");
        assert_eq!(raw.enabled(), [true, true, false, true, true, true, false]);
        let _ = pty.output(Duration::from_millis(50));
        drop(raw);
        let teardown = pty.output(Duration::from_millis(150));
        let expected = [
            seq::KITTY_POP,
            seq::FOCUS_OFF,
            seq::PASTE_OFF,
            seq::CURSOR_SHOW,
            seq::SGR_RESET,
            seq::ALT_SCREEN_OFF,
        ]
        .concat();
        assert_eq!(teardown, expected);
    }

    #[test]
    fn mouse_levels() {
        let Some(pty) = Pty::open() else { return };
        let mut raw = RawMode::enter(pty.slave_fd()).expect("enter raw mode");
        raw.set_mouse(MouseMode::Click).expect("click");
        assert_eq!(
            pty.output(Duration::from_millis(150)),
            [seq::MOUSE_OFF, seq::MOUSE_CLICK_ON, seq::MOUSE_SGR_ON].concat()
        );
        raw.set_mouse(MouseMode::Drag).expect("drag");
        assert_eq!(
            pty.output(Duration::from_millis(150)),
            [seq::MOUSE_OFF, seq::MOUSE_DRAG_ON, seq::MOUSE_SGR_ON].concat()
        );
        raw.set_mouse(MouseMode::Off).expect("off");
        assert_eq!(pty.output(Duration::from_millis(150)), seq::MOUSE_OFF);
        assert!(!raw.enabled()[2]);
        assert_eq!(MouseMode::default(), MouseMode::Motion);
    }

    #[test]
    fn raw_input_arrives_byte_by_byte() {
        let Some(pty) = Pty::open() else { return };
        let raw = RawMode::enter(pty.slave_fd()).expect("enter raw mode");
        pty.type_bytes(b"a\x03\x1b[A");
        let ready = poll_fds(
            &[(raw.input_fd(), Interest::Read)],
            Some(Duration::from_secs(5)),
        )
        .expect("poll");
        assert_eq!(ready.len(), 1);
        let mut buf = [0u8; 16];
        let mut got = Vec::new();
        while got.len() < 5 {
            let n = read_fd(raw.input_fd(), &mut buf).expect("read");
            got.extend_from_slice(&buf[..n]);
        }
        // Ctrl+C arrives as byte 3, not as a signal, and nothing is echoed back.
        assert_eq!(got, b"a\x03\x1b[A");
        assert!(pty.output(Duration::from_millis(30)).is_empty());
    }

    #[test]
    fn panic_hook_restores_active_terminals() {
        let Some(pty) = Pty::open() else { return };
        let fd = pty.slave_fd();
        let before = flags(fd);
        let mut raw = RawMode::enter(fd).expect("enter raw mode");
        raw.set_alt_screen(true).expect("alt screen");
        let _ = pty.output(Duration::from_millis(100));
        // What the hook does (for this terminal only: tests run in parallel), without panicking
        // this test thread.
        restore_selected(|entry| entry.in_fd == fd);
        assert_eq!(flags(fd), before);
        let bytes = pty.output(Duration::from_millis(150));
        assert!(bytes.ends_with(seq::ALT_SCREEN_OFF), "{bytes:?}");
        // The terminal is no longer registered; the handle's drop is a no-op.
        assert!(lock_active().iter().all(|entry| entry.in_fd != fd));
        drop(raw);
        assert_eq!(flags(fd), before);
    }

    /// Not a test of its own: the body of the child process of the signal tests below, which
    /// start this test binary on a pty with `ZC_TERM_SIGNAL_CHILD` set (without it this returns
    /// at once). Modes: `guarded` (the default guard), `opt-out` (`restore_on_signals: false`),
    /// `own-handler` (the program subscribes its own `SIGTERM` pipe after entering raw mode).
    /// It writes `<ready>`, `<resumed>` whenever [`resume_count`] moves, `<own SIGTERM>` when its
    /// own pipe fires, and `<bye>` after dropping the raw mode; `q` typed on the pty ends it.
    #[test]
    fn signal_child() {
        let Ok(mode) = std::env::var("ZC_TERM_SIGNAL_CHILD") else {
            return;
        };
        let mut raw = RawMode::enter_split_with(0, 1, mode != "opt-out").expect("raw mode");
        raw.set_alt_screen(true).expect("alt screen");
        raw.set_cursor_visible(false).expect("cursor");
        raw.set_mouse(MouseMode::Drag).expect("mouse");
        raw.set_bracketed_paste(true).expect("paste");
        raw.set_focus_events(true).expect("focus");
        let own = (mode == "own-handler")
            .then(|| SignalPipe::install(&[libc::SIGTERM]).expect("own SIGTERM pipe"));
        raw.write(b"<ready>").expect("write");
        let mut seen = resume_count();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < deadline {
            let mut fds = vec![(0, Interest::Read)];
            if let Some(pipe) = &own {
                fds.push((pipe.fd(), Interest::Read));
            }
            let ready = poll_fds(&fds, Some(Duration::from_millis(10))).expect("poll");
            if ready.iter().any(|entry| entry.index == 1) {
                raw.write(b"<own SIGTERM>").expect("write");
                break;
            }
            if ready.iter().any(|entry| entry.index == 0) {
                let mut buf = [0u8; 16];
                let n = read_fd(0, &mut buf).unwrap_or(0);
                if n == 0 || buf[..n].contains(&b'q') {
                    break;
                }
            }
            if resume_count() != seen {
                seen = resume_count();
                raw.write(b"<resumed>").expect("write");
            }
        }
        drop(raw);
        write_all_fd(1, b"<bye>").expect("write");
    }

    /// This test binary on a pty, running [`signal_child`] in `mode`; `None` (the test skips,
    /// saying so) only when the system has no ptys.
    fn spawn_child(mode: &str) -> Option<zc_rt::pty::Pty> {
        Pty::open()?;
        let exe = std::env::current_exe().expect("the test binary's path");
        let spec = zc_rt::child::ChildSpec::new(exe.to_string_lossy().into_owned())
            .args([
                "raw::tests::signal_child",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("ZC_TERM_SIGNAL_CHILD", mode);
        Some(zc_rt::pty::Pty::spawn(&spec, 24, 80).expect("start the child on a pty"))
    }

    fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack
            .windows(needle.len())
            .position(|window| window == needle)
    }

    /// Reads the child's output into `out` until `marker` appears after `from`, the output ends,
    /// or 10 s pass; true when the marker arrived.
    fn read_until(pty: &zc_rt::pty::Pty, out: &mut Vec<u8>, from: usize, marker: &[u8]) -> bool {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut buf = [0u8; 4096];
        loop {
            if out.len() >= from && find(&out[from..], marker).is_some() {
                return true;
            }
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match pty.read_timeout(&mut buf, Some(left)) {
                Ok(Some(n)) if n > 0 => out.extend_from_slice(&buf[..n]),
                _ => return false,
            }
        }
    }

    /// The child's output after `marker` (which must be there).
    fn after<'a>(out: &'a [u8], marker: &[u8]) -> &'a [u8] {
        let at = find(out, marker).expect("the marker is in the output");
        &out[at + marker.len()..]
    }

    const CHILD_MODES: u16 = ALT_SCREEN | CURSOR_HIDDEN | MOUSE | PASTE | FOCUS;

    #[test]
    fn a_terminating_signal_restores_the_terminal_then_ends_the_process_by_that_signal() {
        for signo in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
            let Some(pty) = spawn_child("guarded") else {
                return;
            };
            let mut out = Vec::new();
            let lossy = |out: &[u8]| String::from_utf8_lossy(out).into_owned();
            assert!(read_until(&pty, &mut out, 0, b"<ready>"), "{}", lossy(&out));
            let ready = find(&out, b"<ready>").expect("ready") + 7;
            pty.signal(signo).expect("signal");
            assert!(
                read_until(&pty, &mut out, ready, seq::ALT_SCREEN_OFF),
                "signal {signo}: {}",
                lossy(&out)
            );
            let exit = pty.wait().expect("wait");
            assert_eq!(exit.signal, Some(signo), "{exit:?}");
            assert_eq!(
                after(&out, b"<ready>"),
                restore_bytes(CHILD_MODES).as_slice(),
                "signal {signo}"
            );
            let (_, _, lflag, _, _) = flags(pty.master_fd());
            assert_ne!(lflag & libc::ICANON, 0, "signal {signo}: termios restored");
        }
    }

    #[test]
    fn without_the_guard_a_signal_leaves_the_terminal_raw() {
        let Some(pty) = spawn_child("opt-out") else {
            return;
        };
        let mut out = Vec::new();
        assert!(read_until(&pty, &mut out, 0, b"<ready>"));
        pty.signal(libc::SIGTERM).expect("signal");
        let exit = pty.wait().expect("wait");
        assert_eq!(exit.signal, Some(libc::SIGTERM));
        let ready = out.len();
        read_until(&pty, &mut out, ready, seq::ALT_SCREEN_OFF);
        assert!(find(after(&out, b"<ready>"), seq::ALT_SCREEN_OFF).is_none());
        let (_, _, lflag, _, _) = flags(pty.master_fd());
        assert_eq!(lflag & libc::ICANON, 0, "nothing restored the termios");
    }

    #[test]
    fn a_program_that_subscribes_the_signal_itself_keeps_control() {
        let Some(pty) = spawn_child("own-handler") else {
            return;
        };
        let mut out = Vec::new();
        assert!(read_until(&pty, &mut out, 0, b"<ready>"));
        pty.signal(libc::SIGTERM).expect("signal");
        assert!(
            read_until(&pty, &mut out, 0, b"<bye>"),
            "{}",
            String::from_utf8_lossy(&out)
        );
        let exit = pty.wait().expect("wait");
        assert_eq!((exit.status, exit.signal), (Some(0), None), "{exit:?}");
        let tail = after(&out, b"<ready>");
        let own = find(tail, b"<own SIGTERM>").expect("the program saw its signal");
        assert!(
            find(&tail[..own], seq::ALT_SCREEN_OFF).is_none(),
            "the guard did not restore"
        );
        assert!(
            tail[own..]
                .starts_with(&[b"<own SIGTERM>".as_slice(), &restore_bytes(CHILD_MODES)].concat())
        );
    }

    #[test]
    fn sigtstp_restores_then_sets_the_modes_again_and_sigcont_requests_a_repaint() {
        let Some(pty) = spawn_child("guarded") else {
            return;
        };
        let mut out = Vec::new();
        assert!(read_until(&pty, &mut out, 0, b"<ready>"));
        let ready = out.len();
        pty.signal(libc::SIGTSTP).expect("signal");
        assert!(
            read_until(&pty, &mut out, ready, b"<resumed>"),
            "{}",
            String::from_utf8_lossy(&out)
        );
        let suspended = [
            restore_bytes(CHILD_MODES),
            enable_bytes(CHILD_MODES, MouseMode::Drag),
        ]
        .concat();
        assert!(after(&out, b"<ready>").starts_with(&suspended));
        let first = out.len();
        pty.signal(libc::SIGCONT).expect("signal");
        assert!(read_until(&pty, &mut out, first, b"<resumed>"));
        pty.write_all(b"q").expect("type q");
        assert!(read_until(&pty, &mut out, first, b"<bye>"));
        let exit = pty.wait().expect("wait");
        assert_eq!((exit.status, exit.signal), (Some(0), None), "{exit:?}");
    }

    #[test]
    fn enable_bytes_set_the_recorded_modes_in_setup_order() {
        assert!(enable_bytes(0, MouseMode::Off).is_empty());
        assert_eq!(
            enable_bytes(
                ALT_SCREEN | CURSOR_HIDDEN | MOUSE | PASTE | FOCUS | KITTY | SYNC,
                MouseMode::Click
            ),
            [
                seq::ALT_SCREEN_ON,
                seq::CURSOR_HIDE,
                seq::MOUSE_OFF,
                seq::MOUSE_CLICK_ON,
                seq::MOUSE_SGR_ON,
                seq::PASTE_ON,
                seq::FOCUS_ON,
                seq::KITTY_PUSH,
            ]
            .concat()
        );
    }

    #[test]
    fn write_all_and_read_fd_on_a_pipe() {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: `fds` is a live array of two ints, as `pipe` requires.
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        write_all_fd(fds[1], b"hello").expect("write");
        let mut buf = [0u8; 8];
        assert_eq!(read_fd(fds[0], &mut buf).expect("read"), 5);
        assert_eq!(&buf[..5], b"hello");
        // SAFETY: closing the write end makes the read end report end of file.
        unsafe { libc::close(fds[1]) };
        assert_eq!(read_fd(fds[0], &mut buf).expect("eof"), 0);
        // SAFETY: the read end was opened above and is closed once.
        unsafe { libc::close(fds[0]) };
    }
}
