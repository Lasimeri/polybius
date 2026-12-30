//! The fourth piece of the renderer, a file of the port's own: what the terminal sends becomes
//! events of the interface. The original has no such file; there its terminal library does this.
//!
//! NOTHING IN THE PROGRAM CALLS THIS FILE YET: the maker in `renderer.rs` makes the
//! [`TuiTerminalInput`], and nothing outside the tests calls that maker.
//!
//! THE THREAD is `tui-input`, started by `TuiTerminalRenderer::read_from` in `renderer.rs`; this
//! file holds its loop, [`read_input`], and what it reads from. It is woken by bytes, by another
//! size of the terminal, by its waker, and by [`ESCAPE_TIMEOUT`] where a lone escape byte may be a
//! key. It ends by the token of the renderer's life, by a read that fails, by the end of the input
//! or by a panic. Nobody waits for it.
//!
//! HOW A READ THAT WAITS IS ENDED. `read_fd` blocks and nothing wakes it, so it is never begun
//! before a poll has said that the terminal can be read. The poll looks at the waker too, and the
//! token wakes that; the waker stays woken, so an end that comes before the poll is not lost. It
//! is looked at first: bytes that wait then stay unread, for whoever has the terminal next.
//! BEHIND THE RETURN OF `destroy` at most one read that was under way can still end, and what it
//! read is dropped; no read is begun behind the wake. An event whose sending had begun can still
//! arrive.
//! A LIMIT: where somebody else reads the terminal between the poll and the read, the read blocks
//! and nothing ends it. The descriptor is not made non-blocking, because the shell shares that
//! flag.
//!
//! ANOTHER SIZE comes as the signal SIGWINCH, which [`TuiTerminalInput`] watches. The handler is
//! the process's. Other pipes can watch the same signal beside this one, up to the limit of
//! `zc_rt::signal`; the handler from before comes back when the last of them is dropped.
//!
//! A PASTE is handed on whole, as the decoder gives it and without a limit of size.
//!
//! A REPORT OF THE MOUSE is handed on as the decoder gives it; `renderer_mouse.rs` says what comes
//! of it.
//!
//! DROPPED UNTIL ITS PIECE STANDS: a reply of the terminal (the questions).
//!
//! RECORDED DEVIATIONS
//! - A focus report is dropped: no piece asks for it.
//! - A key that types no text has an empty `sequence` and an empty `raw`, where the library gives
//!   what the terminal sent; Ctrl with a letter has its control byte. The decoder keeps no bytes.
//! - A key with Super is dropped, the port's own choice: the interface's key has no member for it,
//!   and without one it would type its letter.
//!
//! NOT COMPARED WITH THE ORIGINAL, whose library stands in neither source tree: the names
//! `linefeed`, `insert` and `f1` to `f35`, and that `linefeed` comes without Ctrl. The other names
//! are the ones that the interface's files compare.
//!
//! KEYS THAT CANNOT BE TOLD APART: Ctrl+I and Tab; Ctrl+M and Enter; Ctrl+J and a line feed;
//! Ctrl+[ and Escape; Ctrl+H, Ctrl+Backspace and Backspace where the terminal sends 0x08;
//! Shift+Enter and Enter without the kitty protocol; a held key and a pressed one; Alt with a key,
//! and Escape followed by that key within the limit.
//!
//! What is typed and pasted is a user's content: no type here has a debug text, and no error, log
//! line or panic text of this file names any of it. This file takes no lock.
//!
//! NOT TESTED: the signal itself, a descriptor that is not open, a real terminal.

use std::io;
use std::os::fd::RawFd;
use std::sync::Arc;
use std::time::Duration;

use zc_rt::poll::{Interest, Ready, Waker, poll_fds};
use zc_rt::signal::SignalPipe;
use zc_rt::{CancelToken, RtResult};
use zc_term::event::{Event, KeyCode, KeyEvent, Mods, MouseEvent};
use zc_term::input::{Decoder, ESCAPE_TIMEOUT};
use zc_term::raw::read_fd;

use crate::app_keyboard::TuiKeyboardKey;
use crate::app_selection_keyboard::TuiKeyEvent;
use crate::tui::TuiRendererEvent;

/// What ended a wait for input.
pub(crate) enum TuiRead {
    /// Bytes came.
    Bytes,
    /// The limit passed.
    Quiet,
    /// The terminal may have another size.
    Resized,
    /// The waker was called.
    Woken,
}

/// Where the bytes come from. Its reads come from one thread.
pub(crate) trait TuiInput: Send {
    /// Waits for input, at most `limit` where there is one, and puts it into `bytes` in the place
    /// of what stands there. The end of the input is an error.
    fn read(&mut self, limit: Option<Duration>, bytes: &mut Vec<u8>) -> io::Result<TuiRead>;
    /// What ends the wait of this read and of every later one, from any thread.
    fn waker(&self) -> Box<dyn FnOnce() + Send>;
}

/// The input of a terminal. Public until the maker of the renderer stands.
pub struct TuiTerminalInput {
    terminal: RawFd,
    waker: Arc<Waker>,
    sizes: SignalPipe,
}

impl TuiTerminalInput {
    /// The input of `terminal`, an open descriptor of a terminal in raw mode that outlives this.
    pub fn new(terminal: RawFd) -> RtResult<TuiTerminalInput> {
        Ok(TuiTerminalInput {
            terminal,
            waker: Arc::new(Waker::new()?),
            sizes: SignalPipe::install(&[libc::SIGWINCH])?,
        })
    }
}

impl TuiInput for TuiTerminalInput {
    fn read(&mut self, limit: Option<Duration>, bytes: &mut Vec<u8>) -> io::Result<TuiRead> {
        bytes.clear();
        let watched = [self.waker.fd(), self.sizes.fd(), self.terminal];
        let ready = poll_fds(&watched.map(|fd| (fd, Interest::Read)), limit)
            .map_err(|_| io::Error::other("the wait for the terminal failed"))?;
        let ready_at = |index: usize| ready.iter().find(|ready| ready.index == index);
        if ready_at(0).is_some() {
            return Ok(TuiRead::Woken);
        }
        if ready_at(1).is_some() {
            self.sizes.drain();
            return Ok(TuiRead::Resized);
        }
        let Some(terminal) = ready_at(2) else {
            return Ok(TuiRead::Quiet);
        };
        // A descriptor that is not open is ready for ever and can never be read.
        if !Ready::can_read(terminal) {
            return Err(io::Error::other("the terminal cannot be read"));
        }
        let mut buffer = [0u8; 4096];
        match read_fd(self.terminal, &mut buffer) {
            Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => {
                bytes.extend_from_slice(&buffer[..count]);
                Ok(TuiRead::Bytes)
            }
            // Somebody else took them, on a descriptor that somebody else made non-blocking.
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(TuiRead::Bytes),
            Err(error) => Err(error),
        }
    }

    fn waker(&self) -> Box<dyn FnOnce() + Send> {
        let waker = Arc::clone(&self.waker);
        Box::new(move || waker.wake())
    }
}

/// Reads `input` until `life` ends or a read fails. Events go to `tell`, a pasted text to `paste`,
/// a report of the mouse to `mouse`; `size_changed` is called where the terminal may have another
/// size.
pub(crate) fn read_input(
    input: &mut dyn TuiInput,
    life: &CancelToken,
    tell: &dyn Fn(TuiRendererEvent),
    paste: &dyn Fn(String),
    mouse: &dyn Fn(MouseEvent),
    size_changed: &dyn Fn(),
) -> io::Result<()> {
    let wake = input.waker();
    let _wakes_at_the_end = life.on_cancel(move |_| wake());
    let mut decoder = Decoder::new();
    let mut bytes = Vec::new();
    loop {
        let limit = decoder.has_pending().then_some(ESCAPE_TIMEOUT);
        let events = match input.read(limit, &mut bytes)? {
            TuiRead::Bytes => decoder.feed(&bytes),
            TuiRead::Quiet => decoder.flush(),
            TuiRead::Resized => {
                size_changed();
                continue;
            }
            TuiRead::Woken => return Ok(()),
        };
        for event in events {
            if life.is_cancelled() {
                return Ok(());
            }
            match event {
                Event::Key(key) => {
                    if let Some(key) = key_of(key) {
                        tell(TuiRendererEvent::Key(key));
                    }
                }
                Event::Resize(..) => size_changed(),
                Event::Paste(text) => paste(text),
                Event::Mouse(event) => mouse(event),
                // It waits for its piece: the questions.
                Event::Reply(_) => {}
                // No piece asks for it.
                Event::Focus(_) => {}
            }
        }
    }
}

/// The key table: a key of the terminal as the interface knows it.
fn key_of(event: KeyEvent) -> Option<TuiKeyboardKey> {
    let mods = event.mods;
    if mods.contains(Mods::SUPER) {
        return None;
    }
    let alt = mods.contains(Mods::ALT);
    let mut ctrl = mods.contains(Mods::CTRL);
    let mut shift = mods.contains(Mods::SHIFT);
    let mut text = event.text().map(String::from).unwrap_or_default();
    let name = match event.code {
        KeyCode::Char('j') if mods == Mods::CTRL => {
            ctrl = false;
            text = "\n".to_string();
            "linefeed".to_string()
        }
        KeyCode::Char(' ') => "space".to_string(),
        KeyCode::Char(typed) => {
            shift |= typed.is_ascii_uppercase();
            let letter = typed.to_ascii_lowercase();
            if ctrl && !alt && letter.is_ascii_lowercase() {
                text = char::from(letter as u8 & 0x1f).to_string();
            }
            // A character beyond ASCII has no name: its text stands for it.
            if letter.is_ascii_graphic() {
                letter.to_string()
            } else {
                String::new()
            }
        }
        KeyCode::Enter => "return".to_string(),
        KeyCode::Tab => "tab".to_string(),
        KeyCode::BackTab => {
            shift = true;
            "tab".to_string()
        }
        KeyCode::Backspace => "backspace".to_string(),
        KeyCode::Delete => "delete".to_string(),
        KeyCode::Insert => "insert".to_string(),
        KeyCode::Esc => "escape".to_string(),
        KeyCode::Up => "up".to_string(),
        KeyCode::Down => "down".to_string(),
        KeyCode::Left => "left".to_string(),
        KeyCode::Right => "right".to_string(),
        KeyCode::Home => "home".to_string(),
        KeyCode::End => "end".to_string(),
        KeyCode::PageUp => "pageup".to_string(),
        KeyCode::PageDown => "pagedown".to_string(),
        KeyCode::F(number) => format!("f{number}"),
    };
    Some(TuiKeyboardKey {
        raw: text.clone(),
        key: TuiKeyEvent {
            name,
            ctrl,
            meta: alt,
            shift,
            sequence: text,
        },
        option: alt,
        ..TuiKeyboardKey::default()
    })
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::fs::File;
    use std::io::Write as _;
    use std::os::fd::AsRawFd as _;

    use zc_rt::poll::pipe_cloexec;

    use super::*;

    /// No passing run waits this long.
    const WATCHDOG: Option<Duration> = Some(Duration::from_secs(5));

    /// Plays the given reads, then is woken.
    struct Played {
        reads: VecDeque<(TuiRead, Vec<u8>)>,
        /// Whether each read had a limit.
        limits: Vec<bool>,
    }

    impl TuiInput for Played {
        fn read(&mut self, limit: Option<Duration>, bytes: &mut Vec<u8>) -> io::Result<TuiRead> {
            self.limits.push(limit.is_some());
            let Some((read, played)) = self.reads.pop_front() else {
                return Ok(TuiRead::Woken);
            };
            *bytes = played;
            Ok(read)
        }

        fn waker(&self) -> Box<dyn FnOnce() + Send> {
            Box::new(|| ())
        }
    }

    /// What came of the reads: the keys, the calls of `size_changed`, the limits.
    fn played(reads: Vec<(TuiRead, Vec<u8>)>) -> (Vec<TuiKeyboardKey>, usize, Vec<bool>) {
        played_with(reads, &|_| panic!("a paste that no test sent"))
    }

    fn played_with(
        reads: Vec<(TuiRead, Vec<u8>)>,
        paste: &dyn Fn(String),
    ) -> (Vec<TuiKeyboardKey>, usize, Vec<bool>) {
        let mut input = Played {
            reads: reads.into(),
            limits: Vec::new(),
        };
        let keys = RefCell::new(Vec::new());
        let sizes = Cell::new(0);
        let tell = |event| match event {
            TuiRendererEvent::Key(key) => keys.borrow_mut().push(key),
            _ => panic!("an event that is no key"),
        };
        let size_changed = || sizes.set(sizes.get() + 1);
        let life = CancelToken::new();
        // A report of the mouse has its test in `renderer.rs`.
        let mouse = |_| ();
        let read = read_input(&mut input, &life, &tell, paste, &mouse, &size_changed);
        assert!(read.is_ok(), "the reads end by the waker");
        (keys.into_inner(), sizes.get(), input.limits)
    }

    fn bytes(sent: &[u8]) -> (TuiRead, Vec<u8>) {
        (TuiRead::Bytes, sent.to_vec())
    }

    #[test]
    fn every_key_has_its_row() {
        // What the terminal sends, the name, the modifiers (c, m, s), the text.
        let rows: [(&[u8], &str, &str, &str); 33] = [
            (b"a", "a", "", "a"),
            (b"A", "a", "s", "A"),
            (b"7", "7", "", "7"),
            (b"/", "/", "", "/"),
            (b" ", "space", "", " "),
            (b"\xc3\xa9", "", "", "\u{e9}"),
            (b"\x16", "v", "c", "\x16"),
            (b"\x03", "c", "c", "\x03"),
            (b"\n", "linefeed", "", "\n"),
            (b"\0", "space", "c", ""),
            (b"\r", "return", "", ""),
            (b"\x1b", "escape", "", ""),
            (b"\t", "tab", "", ""),
            (b"\x1b[Z", "tab", "s", ""),
            (b"\x7f", "backspace", "", ""),
            (b"\x1b[3~", "delete", "", ""),
            (b"\x1b[2~", "insert", "", ""),
            (b"\x1b[A", "up", "", ""),
            (b"\x1b[B", "down", "", ""),
            (b"\x1b[C", "right", "", ""),
            (b"\x1b[D", "left", "", ""),
            (b"\x1b[H", "home", "", ""),
            (b"\x1b[F", "end", "", ""),
            (b"\x1b[5~", "pageup", "", ""),
            (b"\x1b[6~", "pagedown", "", ""),
            (b"\x1bOP", "f1", "", ""),
            (b"\x1b[24~", "f12", "", ""),
            (b"\x1ba", "a", "m", ""),
            (b"\x1bA", "a", "ms", ""),
            (b"\x1b\r", "return", "m", ""),
            (b"\x1b[1;5A", "up", "c", ""),
            (b"\x1b[1;2B", "down", "s", ""),
            (b"\x1b[1;3C", "right", "m", ""),
        ];
        let differ: Vec<usize> = (0..rows.len())
            .filter(|&row| {
                let (sent, name, mods, text) = rows[row];
                let expected = TuiKeyboardKey {
                    key: TuiKeyEvent {
                        name: name.to_string(),
                        ctrl: mods.contains('c'),
                        meta: mods.contains('m'),
                        shift: mods.contains('s'),
                        sequence: text.to_string(),
                    },
                    option: mods.contains('m'),
                    raw: text.to_string(),
                    ..TuiKeyboardKey::default()
                };
                let (keys, ..) = played(vec![bytes(sent), (TuiRead::Quiet, Vec::new())]);
                keys != [expected]
            })
            .collect();
        assert!(differ.is_empty(), "rows that differ: {differ:?}");
        let (keys, ..) = played(vec![bytes(b"\x1b[97;9u")]);
        assert!(keys.is_empty(), "a key with Super is dropped");
    }

    #[test]
    fn a_key_split_across_two_reads_is_one_key() {
        let (keys, _, limits) = played(vec![bytes(b"\x1b["), bytes(b"A")]);
        assert!(keys.len() == 1 && keys[0].key.name == "up");
        assert_eq!(limits, [false, true, false]);
    }

    #[test]
    fn a_lone_escape_is_a_key_behind_the_limit() {
        let (keys, _, limits) = played(vec![bytes(b"\x1b"), (TuiRead::Quiet, Vec::new())]);
        assert!(keys.len() == 1 && keys[0].key.name == "escape");
        assert_eq!(limits, [false, true, false]);
    }

    #[test]
    fn another_size_is_told_once() {
        let (keys, sizes, _) = played(vec![(TuiRead::Resized, Vec::new())]);
        assert_eq!((keys.len(), sizes), (0, 1));
    }

    #[test]
    fn what_waits_for_its_piece_is_dropped_and_the_key_behind_it_arrives() {
        let sent = b"\x1b[200~x\x1b[201~\x1b[<0;1;1M\x1b[I\x1b[?1;2ck";
        let pastes = RefCell::new(Vec::new());
        let paste = |text| pastes.borrow_mut().push(text);
        let (keys, sizes, _) = played_with(vec![bytes(sent)], &paste);
        assert!(keys.len() == 1 && keys[0].key.name == "k");
        assert_eq!(sizes, 0);
        assert!(pastes.into_inner() == ["x"], "the paste is handed on once");
    }

    /// Over a pipe: no terminal is opened.
    #[test]
    fn the_input_of_a_descriptor_gives_bytes_then_its_end_and_the_waker_comes_first() {
        let (read, write) = pipe_cloexec().expect("a pipe");
        let mut write = File::from(write);
        let mut input = TuiTerminalInput::new(read.as_raw_fd()).expect("the input");
        let mut got = Vec::new();
        let quiet = input.read(Some(Duration::ZERO), &mut got);
        assert!(matches!(quiet, Ok(TuiRead::Quiet)), "nothing was sent");
        write.write_all(b"ab").expect("the pipe takes it");
        let sent = input.read(WATCHDOG, &mut got);
        assert!(matches!(sent, Ok(TuiRead::Bytes)) && got == b"ab", "bytes");
        write.write_all(b"c").expect("the pipe takes it");
        let mut other = TuiTerminalInput::new(read.as_raw_fd()).expect("the input");
        (other.waker())();
        let woken = other.read(WATCHDOG, &mut got);
        assert!(
            matches!(woken, Ok(TuiRead::Woken)) && got.is_empty(),
            "woken"
        );
        drop(write);
        let left = input.read(WATCHDOG, &mut got);
        assert!(matches!(left, Ok(TuiRead::Bytes)) && got == b"c", "unread");
        let end = input.read(WATCHDOG, &mut got);
        assert!(end.is_err_and(|error| error.kind() == io::ErrorKind::UnexpectedEof));
    }
}
