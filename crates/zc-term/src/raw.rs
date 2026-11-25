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
//! terminal back. A process killed by a signal cannot restore anything: handle SIGTERM and
//! SIGHUP in the program (see `zc_rt::signal`) and drop the terminal.
//!
//! The state of every active `RawMode` (descriptors, saved termios, enabled modes) lives in one
//! process-wide list, which is what lets the panic hook restore terminals it has no handle to.

use std::io;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once, TryLockError};

use zc_rt::error::RtError;
use zc_rt::poll::{Interest, poll_fds};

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

/// One active raw mode: what to undo.
struct Entry {
    id: u64,
    in_fd: RawFd,
    out_fd: RawFd,
    termios: libc::termios,
    modes: u16,
}

static ACTIVE: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static HOOK: Once = Once::new();

fn lock_active() -> MutexGuard<'static, Vec<Entry>> {
    ACTIVE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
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

/// Restores and unregisters the active entries `select` accepts, newest first. Never blocks:
/// when another thread holds the list, nothing is restored.
fn restore_selected(select: impl Fn(&Entry) -> bool) {
    let mut entries = match ACTIVE.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return,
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
    /// (`OPOST`, `ONLCR`) so that text printed by other code does not stair-step.
    pub fn enter_split(in_fd: RawFd, out_fd: RawFd) -> io::Result<RawMode> {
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
        });
        // SAFETY: `raw` is a fully initialised termios the call only reads.
        if unsafe { libc::tcsetattr(in_fd, libc::TCSANOW, &raw) } != 0 {
            let error = io::Error::last_os_error();
            lock_active().retain(|entry| entry.id != id);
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
