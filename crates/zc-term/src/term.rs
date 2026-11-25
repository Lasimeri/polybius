//! The terminal as the program sees it: raw mode, the two grids, frames and events.
//!
//! A frame is `draw` then `flush`. [`Terminal::draw`] clears the back grid and lets the program
//! paint the whole screen into it (immediate mode); [`Terminal::flush`] diffs the back grid
//! against what the terminal currently shows (the front grid), wraps the bytes in synchronized
//! output and writes them with ONE `write` call, then swaps the grids. A frame that changes
//! nothing writes nothing. After a resize, or a failed write, the next flush repaints
//! everything.
//!
//! [`Terminal::poll_event`] waits for typed input (decoded by [`crate::input::Decoder`], with the
//! escape timeout) and for the `SIGWINCH` self-pipe, so a resize arrives as [`Event::Resize`].
//! The wait goes through `zc_rt::poll::poll_fds`.
//!
//! Dropping the terminal restores it, and so do `SIGINT`, `SIGTERM` and `SIGHUP` unless
//! [`TerminalOptions::restore_on_signals`] is off (see [`crate::raw`]). After the process
//! continues from a stop, the next event is [`Event::Resize`] with a full repaint due.

use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::time::{Duration, Instant};

use zc_rt::error::RtError;
use zc_rt::poll::{Interest, poll_fds};
use zc_rt::signal::SignalPipe;

use crate::cell::ColorDepth;
use crate::diff::{DiffOptions, diff_with, full_with};
use crate::event::{Event, Reply};
use crate::grid::Grid;
use crate::input::{Decoder, ESCAPE_TIMEOUT};
use crate::raw::{self, MouseMode, RawMode, read_fd, seq, write_all_fd};
use crate::size::terminal_size;

/// What [`Terminal::open_with`] switches on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalOptions {
    /// Use the alternate screen.
    pub alt_screen: bool,
    /// Mouse reporting level.
    pub mouse: MouseMode,
    /// Bracketed paste.
    pub bracketed_paste: bool,
    /// Focus in and out reports.
    pub focus_events: bool,
    /// Push the kitty keyboard protocol flags (ignored by terminals that do not know them).
    pub kitty_keyboard: bool,
    /// Wrap every frame in synchronized output (mode 2026; ignored by terminals without it).
    pub sync_output: bool,
    /// The colour depth to write; `None` detects it from `ZC_COLOR`, `COLORTERM` and `TERM`.
    pub color: Option<ColorDepth>,
    /// Restore the terminal when `SIGINT`, `SIGTERM` or `SIGHUP` ends the process, and handle
    /// `SIGTSTP` / `SIGCONT` (see [`crate::raw`]). `false` for programs that handle these signals
    /// themselves.
    pub restore_on_signals: bool,
}

impl Default for TerminalOptions {
    fn default() -> Self {
        TerminalOptions {
            alt_screen: true,
            mouse: MouseMode::Motion,
            bracketed_paste: true,
            focus_events: true,
            kitty_keyboard: true,
            sync_output: true,
            color: None,
            restore_on_signals: true,
        }
    }
}

/// An open terminal.
pub struct Terminal {
    // Field order matters: `raw` restores the terminal on drop and must run while `tty` (the
    // descriptor it writes to) is still open.
    raw: RawMode,
    tty: Option<OwnedFd>,
    in_fd: RawFd,
    out_fd: RawFd,
    winch: SignalPipe,
    decoder: Decoder,
    /// When the decoder started holding an unfinished sequence (the last read that left one).
    pending_since: Option<Instant>,
    queue: VecDeque<Event>,
    front: Grid,
    back: Grid,
    drawn: bool,
    force_full: bool,
    size: (u16, u16),
    depth: ColorDepth,
    sync_output: bool,
    out: Vec<u8>,
    read_buf: Vec<u8>,
    /// [`raw::resume_count`] as of the last repaint decision.
    resumes: u64,
}

fn rt_to_io(error: RtError) -> io::Error {
    match error {
        RtError::Io(error) => error,
        other => io::Error::other(other.to_string()),
    }
}

fn is_tty(fd: RawFd) -> bool {
    // SAFETY: `isatty` only inspects the descriptor.
    unsafe { libc::isatty(fd) == 1 }
}

fn open_dev_tty() -> io::Result<OwnedFd> {
    // SAFETY: the path is a NUL-terminated literal; `open` returns a new descriptor or -1.
    let fd = unsafe {
        libc::open(
            c"/dev/tty".as_ptr(),
            libc::O_RDWR | libc::O_CLOEXEC | libc::O_NOCTTY,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just returned by `open` and nothing else owns it.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

impl Terminal {
    /// Opens the controlling terminal `/dev/tty`, or stdin and stdout when both are terminals,
    /// with the default [`TerminalOptions`].
    pub fn open() -> io::Result<Terminal> {
        Terminal::open_with(&TerminalOptions::default())
    }

    /// [`Terminal::open`] with options.
    pub fn open_with(options: &TerminalOptions) -> io::Result<Terminal> {
        match open_dev_tty() {
            Ok(tty) => {
                let fd = tty.as_raw_fd();
                Terminal::setup(fd, fd, Some(tty), options)
            }
            Err(_) if is_tty(libc::STDIN_FILENO) && is_tty(libc::STDOUT_FILENO) => {
                Terminal::setup(libc::STDIN_FILENO, libc::STDOUT_FILENO, None, options)
            }
            Err(error) => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("no terminal: /dev/tty cannot be opened ({error}) and stdio is not a tty"),
            )),
        }
    }

    /// Opens the terminal on the given descriptors (input and output may be the same). The
    /// descriptors stay open and belong to the caller, who keeps them open for the life of the
    /// `Terminal`. Used for ptys and tests.
    pub fn open_fds(
        in_fd: RawFd,
        out_fd: RawFd,
        options: &TerminalOptions,
    ) -> io::Result<Terminal> {
        Terminal::setup(in_fd, out_fd, None, options)
    }

    fn setup(
        in_fd: RawFd,
        out_fd: RawFd,
        tty: Option<OwnedFd>,
        options: &TerminalOptions,
    ) -> io::Result<Terminal> {
        let mut raw = RawMode::enter_split_with(in_fd, out_fd, options.restore_on_signals)?;
        let winch = SignalPipe::install(&[libc::SIGWINCH]).map_err(rt_to_io)?;
        if options.alt_screen {
            raw.set_alt_screen(true)?;
        }
        raw.set_cursor_visible(false)?;
        raw.set_mouse(options.mouse)?;
        if options.bracketed_paste {
            raw.set_bracketed_paste(true)?;
        }
        if options.focus_events {
            raw.set_focus_events(true)?;
        }
        if options.kitty_keyboard {
            raw.set_kitty_keyboard(true)?;
        }
        let size = terminal_size(out_fd);
        Ok(Terminal {
            raw,
            tty,
            in_fd,
            out_fd,
            winch,
            decoder: Decoder::new(),
            pending_since: None,
            queue: VecDeque::new(),
            front: Grid::new(size.0, size.1),
            back: Grid::new(size.0, size.1),
            drawn: false,
            force_full: true,
            size,
            depth: options.color.unwrap_or_else(ColorDepth::detect),
            sync_output: options.sync_output,
            out: Vec::new(),
            read_buf: vec![0u8; 8192],
            resumes: raw::resume_count(),
        })
    }

    /// Suspends the process like Ctrl+Z in a cooked terminal (see [`raw::suspend`]): the
    /// terminal is restored, the process stops, and after it continues the modes are set again
    /// and the next [`Terminal::poll_event`] reports [`Event::Resize`] with a full repaint due.
    pub fn suspend(&mut self) {
        raw::suspend();
    }

    /// The terminal size `(cols, rows)` as of the last resize event.
    pub fn size(&self) -> (u16, u16) {
        self.size
    }

    /// True when the terminal was opened as `/dev/tty` (and the descriptor belongs to this
    /// `Terminal`), false for stdin and stdout or caller-owned descriptors.
    pub fn owns_tty(&self) -> bool {
        self.tty.is_some()
    }

    /// The colour depth frames are written for.
    pub fn color_depth(&self) -> ColorDepth {
        self.depth
    }

    /// The raw-mode handle, to switch modes at run time (for example to turn mouse reporting
    /// off so that the terminal's own text selection works).
    pub fn raw_mut(&mut self) -> &mut RawMode {
        &mut self.raw
    }

    /// Starts a frame: picks up a pending resize, clears the back grid and calls `paint` to fill
    /// it. Paint the whole screen every time. Nothing reaches the terminal before
    /// [`Terminal::flush`].
    pub fn draw(&mut self, paint: impl FnOnce(&mut Grid)) {
        self.handle_signals();
        self.back.clear();
        paint(&mut self.back);
        self.drawn = true;
    }

    /// Sends the frame painted by the last [`Terminal::draw`]: one `write` call, wrapped in
    /// synchronized output, nothing at all when the screen would not change. Does nothing when
    /// no frame was drawn since the last flush. After an error the next flush repaints the whole
    /// screen.
    pub fn flush(&mut self) -> io::Result<()> {
        if !self.drawn {
            return Ok(());
        }
        self.drawn = false;
        self.out.clear();
        if self.sync_output {
            self.out.extend_from_slice(seq::SYNC_BEGIN);
        }
        let body = self.out.len();
        let options = DiffOptions { color: self.depth };
        if self.force_full {
            full_with(&self.back, &mut self.out, &options);
        } else {
            diff_with(&self.front, &self.back, &mut self.out, &options);
        }
        if self.out.len() == body {
            return Ok(());
        }
        if self.sync_output {
            self.out.extend_from_slice(seq::SYNC_END);
        }
        match write_all_fd(self.out_fd, &self.out) {
            Ok(()) => {
                std::mem::swap(&mut self.front, &mut self.back);
                self.force_full = false;
                Ok(())
            }
            Err(error) => {
                self.force_full = true;
                Err(error)
            }
        }
    }

    /// Forgets what is on the screen: the next flush erases it and repaints everything. Call it
    /// after something else wrote to the terminal.
    pub fn invalidate(&mut self) {
        self.force_full = true;
    }

    /// Writes bytes to the terminal as they are (queries, OSC sequences). The screen state the
    /// terminal tracks is not changed by sequences that only query or set properties.
    pub fn write_raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        write_all_fd(self.out_fd, bytes)
    }

    /// Asks for the background colour (OSC 11); the answer arrives as `Reply::Background`.
    /// Compare its brightness to choose a light or dark theme.
    pub fn request_background(&mut self) -> io::Result<()> {
        self.write_raw(b"\x1b]11;?\x1b\\")
    }

    /// Asks for the foreground colour (OSC 10); the answer arrives as `Reply::Foreground`.
    pub fn request_foreground(&mut self) -> io::Result<()> {
        self.write_raw(b"\x1b]10;?\x1b\\")
    }

    /// Asks for the cursor position; the answer arrives as `Reply::CursorPosition`.
    pub fn request_cursor_position(&mut self) -> io::Result<()> {
        self.decoder.expect_cursor_report(true);
        self.write_raw(b"\x1b[6n")
    }

    /// Asks for the active kitty keyboard flags; the answer (`Reply::KittyKeyboard`) arrives
    /// only from terminals that speak the protocol.
    pub fn request_kitty_keyboard(&mut self) -> io::Result<()> {
        self.write_raw(b"\x1b[?u")
    }

    /// Asks for the primary device attributes. Every terminal answers (`Reply::DeviceAttributes`)
    /// and answers queries in order, so sending this after other queries marks their end.
    pub fn request_device_attributes(&mut self) -> io::Result<()> {
        self.write_raw(b"\x1b[c")
    }

    /// Puts `text` on the system clipboard through OSC 52 (supported by most modern terminals,
    /// sometimes only when enabled in their settings, and by tmux with `set-clipboard on`).
    pub fn copy_to_clipboard(&mut self, text: &str) -> io::Result<()> {
        self.write_raw(&osc52_copy(text))
    }

    /// Waits for the next event. `timeout` is a [`Duration`] or an `Option<Duration>`: `None`
    /// waits for ever, `Duration::ZERO` only looks. Returns `Ok(None)` when the time ran out.
    /// A lone Escape key is held back for [`ESCAPE_TIMEOUT`] in case it starts a sequence.
    ///
    /// Fails when the terminal is gone (end of file) or on an I/O error.
    pub fn poll_event(
        &mut self,
        timeout: impl Into<Option<Duration>>,
    ) -> io::Result<Option<Event>> {
        let deadline = timeout.into().map(|limit| Instant::now() + limit);
        loop {
            if let Some(event) = self.queue.pop_front() {
                return Ok(Some(event));
            }
            let mut wait = deadline.map(|at| at.saturating_duration_since(Instant::now()));
            if let Some(since) = self.pending_since {
                let left = ESCAPE_TIMEOUT.saturating_sub(since.elapsed());
                wait = Some(wait.map_or(left, |w| w.min(left)));
            }
            let fds = [
                (self.in_fd, Interest::Read),
                (self.winch.fd(), Interest::Read),
            ];
            let ready = poll_fds(&fds, wait).map_err(rt_to_io)?;
            if ready.is_empty() {
                if self
                    .pending_since
                    .is_some_and(|since| since.elapsed() >= ESCAPE_TIMEOUT)
                {
                    self.pending_since = None;
                    self.queue.extend(self.decoder.flush());
                    continue;
                }
            } else {
                for entry in &ready {
                    match entry.index {
                        1 => self.handle_signals(),
                        _ => self.read_input()?,
                    }
                }
            }
            if self.queue.is_empty() && deadline.is_some_and(|at| Instant::now() >= at) {
                return Ok(None);
            }
        }
    }

    fn read_input(&mut self) -> io::Result<()> {
        let n = match read_fd(self.in_fd, &mut self.read_buf) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the terminal was closed",
                ));
            }
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error),
        };
        for event in self.decoder.feed(&self.read_buf[..n]) {
            if matches!(event, Event::Reply(Reply::CursorPosition { .. })) {
                self.decoder.expect_cursor_report(false);
            }
            self.queue.push_back(event);
        }
        self.pending_since = self.decoder.has_pending().then(Instant::now);
        Ok(())
    }

    /// Reads the `SIGWINCH` pipe; when the size really changed, or the process continued after a
    /// stop ([`raw::resume_count`] moved), resizes both grids, schedules a full repaint and
    /// queues [`Event::Resize`].
    fn handle_signals(&mut self) {
        let resized = self.winch.drain().contains(&libc::SIGWINCH);
        if !resized {
            return;
        }
        let resumes = raw::resume_count();
        let resumed = resumes != self.resumes;
        self.resumes = resumes;
        let size = terminal_size(self.out_fd);
        if size == self.size && !resumed {
            return;
        }
        self.size = size;
        self.back.resize(size.0, size.1);
        self.front = Grid::new(size.0, size.1);
        self.force_full = true;
        self.queue.push_back(Event::Resize(size.0, size.1));
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = (u32::from(chunk[0]) << 16)
            | (u32::from(chunk.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(BASE64[((word >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The OSC 52 sequence that sets the clipboard (`c`) to `text`.
fn osc52_copy(text: &str) -> Vec<u8> {
    let mut out = b"\x1b]52;c;".to_vec();
    out.extend_from_slice(base64(text.as_bytes()).as_bytes());
    out.extend_from_slice(b"\x1b\\");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{Color, Style};
    use crate::event::{KeyCode, KeyEvent, Mods, MouseButton, MouseEvent, MouseKind};
    use crate::raw::testpty::{Pty, serial};
    use std::sync::MutexGuard;

    /// Generous because a wait ends as soon as the awaited event or output is there.
    const WAIT: Duration = Duration::from_secs(5);

    /// A terminal on a pty plus the lock that keeps the tests one at a time: `zc_rt::signal`
    /// allows 8 subscribers per signal, and a resize test raises SIGWINCH for the whole process.
    struct Session {
        terminal: Terminal,
        _serial: MutexGuard<'static, ()>,
    }

    impl std::ops::Deref for Session {
        type Target = Terminal;
        fn deref(&self) -> &Terminal {
            &self.terminal
        }
    }

    impl std::ops::DerefMut for Session {
        fn deref_mut(&mut self) -> &mut Terminal {
            &mut self.terminal
        }
    }

    fn open(pty: &Pty, options: &TerminalOptions) -> Session {
        let serial = serial();
        pty.set_size(20, 5);
        let terminal = Terminal::open_fds(pty.slave_fd(), pty.slave_fd(), options).expect("open");
        // Drop the setup bytes so that tests see only what they provoke.
        let _ = pty.output(Duration::from_millis(60));
        Session {
            terminal,
            _serial: serial,
        }
    }

    fn quiet() -> TerminalOptions {
        TerminalOptions {
            color: Some(ColorDepth::TrueColor),
            ..TerminalOptions::default()
        }
    }

    #[test]
    fn base64_known_vectors() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded, "{plain:?}");
        }
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
        assert_eq!(base64("\u{e9}".as_bytes()), "w6k=");
    }

    #[test]
    fn osc52_sequence_shape() {
        assert_eq!(osc52_copy("foo"), b"\x1b]52;c;Zm9v\x1b\\");
        assert_eq!(osc52_copy(""), b"\x1b]52;c;\x1b\\");
    }

    #[test]
    fn options_default_to_everything_on() {
        let options = TerminalOptions::default();
        assert!(options.alt_screen && options.bracketed_paste && options.focus_events);
        assert!(options.kitty_keyboard && options.sync_output);
        assert_eq!(options.mouse, MouseMode::Motion);
        assert_eq!(options.color, None);
        assert!(options.restore_on_signals);
    }

    #[test]
    fn open_enables_the_modes_and_drop_restores_them() {
        let _serial = serial();
        let Some(pty) = Pty::open() else { return };
        pty.set_size(30, 10);
        let terminal =
            Terminal::open_fds(pty.slave_fd(), pty.slave_fd(), &quiet()).expect("open the pty");
        assert_eq!(terminal.size(), (30, 10));
        assert_eq!(terminal.color_depth(), ColorDepth::TrueColor);
        let setup = pty.output(WAIT);
        assert_eq!(
            setup,
            [
                seq::ALT_SCREEN_ON,
                seq::CURSOR_HIDE,
                seq::MOUSE_OFF,
                seq::MOUSE_MOTION_ON,
                seq::MOUSE_SGR_ON,
                seq::PASTE_ON,
                seq::FOCUS_ON,
                seq::KITTY_PUSH,
            ]
            .concat()
        );
        drop(terminal);
        let teardown = String::from_utf8_lossy(&pty.output(WAIT)).to_string();
        for needle in ["\x1b[<u", "?1004l", "?2004l", "?1003l", "?25h", "?1049l"] {
            assert!(
                teardown.contains(needle),
                "{needle:?} missing in {teardown:?}"
            );
        }
    }

    #[test]
    fn options_select_the_modes() {
        let _serial = serial();
        let Some(pty) = Pty::open() else { return };
        pty.set_size(20, 5);
        let options = TerminalOptions {
            alt_screen: false,
            mouse: MouseMode::Off,
            bracketed_paste: false,
            focus_events: false,
            kitty_keyboard: false,
            sync_output: false,
            color: Some(ColorDepth::Ansi16),
            restore_on_signals: false,
        };
        let terminal = Terminal::open_fds(pty.slave_fd(), pty.slave_fd(), &options).expect("open");
        assert_eq!(
            pty.output(WAIT),
            [seq::CURSOR_HIDE, seq::MOUSE_OFF].concat()
        );
        assert_eq!(terminal.color_depth(), ColorDepth::Ansi16);
    }

    #[test]
    fn open_fails_on_a_non_terminal() {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: `fds` is a live array of two ints, as `pipe` requires.
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let result = Terminal::open_fds(fds[0], fds[1], &quiet());
        assert_eq!(
            result.err().and_then(|e| e.raw_os_error()),
            Some(libc::ENOTTY)
        );
        // SAFETY: both descriptors were opened above and are closed once.
        unsafe {
            libc::close(fds[0]);
            libc::close(fds[1]);
        }
    }

    #[test]
    fn typed_input_becomes_events() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        assert_eq!(terminal.poll_event(Duration::ZERO).expect("poll"), None);
        pty.type_bytes(b"a\x1b[1;5A\x1b[<0;3;2M");
        let mut events = Vec::new();
        while events.len() < 3 {
            events.push(terminal.poll_event(WAIT).expect("poll").expect("an event"));
        }
        assert_eq!(
            events,
            vec![
                Event::Key(KeyEvent::plain(KeyCode::Char('a'))),
                Event::Key(KeyEvent::new(KeyCode::Up, Mods::CTRL)),
                Event::Mouse(MouseEvent {
                    kind: MouseKind::Down(MouseButton::Left),
                    x: 2,
                    y: 1,
                    mods: Mods::NONE
                }),
            ]
        );
    }

    #[test]
    fn a_sequence_split_across_reads_is_reassembled() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        pty.type_bytes(b"\x1b[200~hel");
        assert_eq!(
            terminal
                .poll_event(Duration::from_millis(60))
                .expect("poll"),
            None
        );
        pty.type_bytes(b"lo\x1b[20");
        assert_eq!(
            terminal
                .poll_event(Duration::from_millis(60))
                .expect("poll"),
            None
        );
        pty.type_bytes(b"1~x");
        assert_eq!(
            terminal.poll_event(WAIT).expect("poll"),
            Some(Event::Paste("hello".to_string()))
        );
        assert_eq!(
            terminal.poll_event(WAIT).expect("poll"),
            Some(Event::Key(KeyEvent::plain(KeyCode::Char('x'))))
        );
    }

    #[test]
    fn a_lone_escape_is_delivered_after_the_escape_timeout() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        pty.type_bytes(b"\x1b");
        let started = Instant::now();
        let event = terminal.poll_event(Duration::from_secs(10)).expect("poll");
        let waited = started.elapsed();
        assert_eq!(event, Some(Event::Key(KeyEvent::plain(KeyCode::Esc))));
        // The byte was read after `started`, and the Escape is released a full timeout later.
        assert!(waited >= ESCAPE_TIMEOUT, "delivered after {waited:?}");
        // A poll that does not wait does not deliver it early, however long the wait for the
        // byte itself was.
        pty.type_bytes(b"\x1b");
        assert_eq!(terminal.poll_event(Duration::ZERO).expect("poll"), None);
        assert_eq!(
            terminal.poll_event(Duration::from_secs(10)).expect("poll"),
            Some(Event::Key(KeyEvent::plain(KeyCode::Esc)))
        );
    }

    #[test]
    fn poll_event_times_out() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        let started = Instant::now();
        assert_eq!(
            terminal
                .poll_event(Some(Duration::from_millis(40)))
                .expect("poll"),
            None
        );
        let waited = started.elapsed();
        assert!(
            waited >= Duration::from_millis(35),
            "returned after {waited:?}"
        );
    }

    #[test]
    fn a_closed_terminal_is_an_error() {
        let _serial = serial();
        let Some(pty) = Pty::open() else { return };
        let Pty { master, slave } = pty;
        let mut terminal =
            Terminal::open_fds(slave.as_raw_fd(), slave.as_raw_fd(), &quiet()).expect("open");
        drop(master);
        let result = terminal.poll_event(Duration::from_secs(2));
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn the_first_flush_repaints_everything_in_one_write() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        terminal.draw(|grid| {
            grid.put(1, 1, "hello", Style::new().bold());
            grid.set_cursor(Some((3, 2)));
        });
        terminal.flush().expect("flush");
        let bytes = pty.output(WAIT);
        let text = String::from_utf8_lossy(&bytes).to_string();
        assert!(bytes.starts_with(seq::SYNC_BEGIN), "{text:?}");
        assert!(bytes.ends_with(seq::SYNC_END), "{text:?}");
        assert!(
            text.contains("\x1b[2J"),
            "the first frame erases the screen: {text:?}"
        );
        assert!(text.contains("\x1b[1mhello"), "{text:?}");
        assert!(
            text.contains("\x1b[3;4H\x1b[?25h"),
            "cursor placed and shown: {text:?}"
        );
    }

    #[test]
    fn unchanged_frames_write_nothing_and_changes_are_small() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        let paint = |text: &'static str| {
            move |grid: &mut Grid| {
                grid.put(0, 0, text, Style::new().fg(Color::Indexed(2)));
            }
        };
        terminal.draw(paint("status: ok"));
        terminal.flush().expect("flush");
        assert!(!pty.output(WAIT).is_empty());
        // Same frame: nothing is written.
        terminal.draw(paint("status: ok"));
        terminal.flush().expect("flush");
        assert!(pty.output(Duration::from_millis(60)).is_empty());
        // Flushing again without drawing is also silent.
        terminal.flush().expect("flush");
        assert!(pty.output(Duration::from_millis(60)).is_empty());
        // One character changes: one move, one character.
        terminal.draw(paint("status: on"));
        terminal.flush().expect("flush");
        let bytes = pty.output(WAIT);
        assert_eq!(
            bytes,
            [
                seq::SYNC_BEGIN,
                b"\x1b[1;10H\x1b[32mn\x1b[0m",
                seq::SYNC_END
            ]
            .concat(),
            "{:?}",
            String::from_utf8_lossy(&bytes)
        );
    }

    #[test]
    fn sync_output_can_be_switched_off() {
        let Some(pty) = Pty::open() else { return };
        let options = TerminalOptions {
            sync_output: false,
            ..quiet()
        };
        let mut terminal = open(&pty, &options);
        terminal.draw(|grid| {
            grid.put(0, 0, "x", Style::DEFAULT);
        });
        terminal.flush().expect("flush");
        let bytes = pty.output(WAIT);
        assert!(!String::from_utf8_lossy(&bytes).contains("?2026"));
    }

    #[test]
    fn invalidate_repaints_everything() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        let paint = |grid: &mut Grid| {
            grid.put(0, 0, "abc", Style::DEFAULT);
        };
        terminal.draw(paint);
        terminal.flush().expect("flush");
        let _ = pty.output(WAIT);
        terminal.invalidate();
        terminal.draw(paint);
        terminal.flush().expect("flush");
        let text = String::from_utf8_lossy(&pty.output(WAIT)).to_string();
        assert!(text.contains("\x1b[2J") && text.contains("abc"), "{text:?}");
    }

    #[test]
    fn colour_depth_reaches_the_frame() {
        let Some(pty) = Pty::open() else { return };
        let options = TerminalOptions {
            color: Some(ColorDepth::Ansi256),
            ..quiet()
        };
        let mut terminal = open(&pty, &options);
        terminal.draw(|grid| {
            grid.put(0, 0, "x", Style::new().fg(Color::Rgb(255, 0, 0)));
        });
        terminal.flush().expect("flush");
        let text = String::from_utf8_lossy(&pty.output(WAIT)).to_string();
        assert!(text.contains("38;5;196"), "{text:?}");
        assert!(!text.contains("38;2;"), "{text:?}");
    }

    #[test]
    fn a_resize_signal_becomes_an_event_and_a_full_repaint() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        assert_eq!(terminal.size(), (20, 5));
        terminal.draw(|grid| {
            grid.put(0, 0, "abc", Style::DEFAULT);
        });
        terminal.flush().expect("flush");
        let _ = pty.output(WAIT);
        pty.set_size(33, 7);
        // SAFETY: `raise` only sends a signal to this thread; SIGWINCH is ignored by default
        // and the handler installed by `SignalPipe` is async-signal-safe.
        assert_eq!(unsafe { libc::raise(libc::SIGWINCH) }, 0);
        assert_eq!(
            terminal.poll_event(WAIT).expect("poll"),
            Some(Event::Resize(33, 7))
        );
        assert_eq!(terminal.size(), (33, 7));
        // The signal without a size change is not an event.
        // SAFETY: as above.
        assert_eq!(unsafe { libc::raise(libc::SIGWINCH) }, 0);
        assert_eq!(
            terminal
                .poll_event(Duration::from_millis(40))
                .expect("poll"),
            None
        );
        let mut seen = (0, 0);
        terminal.draw(|grid| {
            seen = grid.size();
            grid.put(0, 0, "abc", Style::DEFAULT);
        });
        assert_eq!(seen, (33, 7));
        terminal.flush().expect("flush");
        let text = String::from_utf8_lossy(&pty.output(WAIT)).to_string();
        assert!(text.contains("\x1b[2J") && text.contains("abc"), "{text:?}");
    }

    #[test]
    fn a_resume_becomes_a_resize_event_and_a_full_repaint_at_the_same_size() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        terminal.draw(|grid| {
            grid.put(0, 0, "abc", Style::DEFAULT);
        });
        terminal.flush().expect("flush");
        let _ = pty.output(WAIT);
        // What the signal guard does after the process continued from a stop.
        crate::raw::mark_resumed();
        assert_eq!(
            terminal.poll_event(WAIT).expect("poll"),
            Some(Event::Resize(20, 5))
        );
        terminal.draw(|grid| {
            grid.put(0, 0, "abc", Style::DEFAULT);
        });
        terminal.flush().expect("flush");
        let text = String::from_utf8_lossy(&pty.output(WAIT)).to_string();
        assert!(
            text.contains("\x1b[2J") && text.contains("abc"),
            "an unchanged frame is repainted in full: {text:?}"
        );
    }

    #[test]
    fn queries_write_the_expected_sequences() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        terminal.request_background().expect("osc 11");
        terminal.request_foreground().expect("osc 10");
        terminal.request_kitty_keyboard().expect("kitty");
        terminal.request_device_attributes().expect("da1");
        terminal.request_cursor_position().expect("cpr");
        terminal.copy_to_clipboard("foo").expect("osc 52");
        assert_eq!(
            pty.output(WAIT),
            b"\x1b]11;?\x1b\\\x1b]10;?\x1b\\\x1b[?u\x1b[c\x1b[6n\x1b]52;c;Zm9v\x1b\\".to_vec()
        );
    }

    #[test]
    fn replies_come_back_as_events() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        terminal.request_cursor_position().expect("cpr");
        // Row 1 with a modifier-like column is the report while a query is outstanding.
        pty.type_bytes(b"\x1b]11;rgb:ffff/ffff/ffff\x07\x1b[1;5R\x1b[?64;1c");
        let mut events = Vec::new();
        while events.len() < 3 {
            events.push(terminal.poll_event(WAIT).expect("poll").expect("an event"));
        }
        assert_eq!(
            events,
            vec![
                Event::Reply(Reply::Background(255, 255, 255)),
                Event::Reply(Reply::CursorPosition { x: 4, y: 0 }),
                Event::Reply(Reply::DeviceAttributes),
            ]
        );
        // The expectation ended with the report: the same bytes are F3 now.
        pty.type_bytes(b"\x1b[1;5R");
        assert_eq!(
            terminal.poll_event(WAIT).expect("poll"),
            Some(Event::Key(KeyEvent::new(KeyCode::F(3), Mods::CTRL)))
        );
    }

    /// Opt-in (`ZC_TEST_TTY=1`) because it switches the terminal the tests run in to the
    /// alternate screen for a moment. Run it under `script -qec "<test binary> ..." /dev/null`
    /// to give it a controlling terminal.
    #[test]
    fn open_uses_the_controlling_terminal_when_asked_to() {
        if std::env::var_os("ZC_TEST_TTY").is_none() {
            return;
        }
        let _serial = serial();
        let mut terminal = Terminal::open_with(&quiet()).expect("open the controlling terminal");
        assert!(terminal.owns_tty());
        assert!(terminal.size().0 > 0 && terminal.size().1 > 0);
        terminal.draw(|grid| {
            grid.put(
                0,
                0,
                "zc-term controlling terminal test",
                Style::new().bold(),
            );
        });
        terminal.flush().expect("flush");
        // Under `script` the end of its input arrives as Ctrl+D; any event or none is fine.
        terminal
            .poll_event(Duration::from_millis(20))
            .expect("poll");
    }

    #[test]
    fn the_raw_handle_switches_modes_at_run_time() {
        let Some(pty) = Pty::open() else { return };
        let mut terminal = open(&pty, &quiet());
        terminal
            .raw_mut()
            .set_mouse(MouseMode::Off)
            .expect("mouse off");
        assert_eq!(pty.output(WAIT), seq::MOUSE_OFF);
    }
}
