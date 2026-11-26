//! Decoding the byte stream a terminal sends into [`Event`]s.
//!
//! [`Decoder::feed`] takes whatever bytes were read, in any chunking (one byte at a time gives
//! the same events as one big read), and returns the events that are complete. An incomplete
//! escape sequence or UTF-8 character stays buffered until more bytes arrive. A lone `ESC`
//! cannot be told apart from the start of a sequence, so it also stays buffered: the caller
//! waits [`ESCAPE_TIMEOUT`] for more bytes and then calls [`Decoder::flush`].
//!
//! Recognised input:
//!
//! - printable text (UTF-8) and control keys: `0x01..=0x1a` is Ctrl+letter, `0x09` Tab, `0x0d`
//!   Enter, `0x0a` Ctrl+J, `0x08` and `0x7f` Backspace (a terminal that sends `0x08` for
//!   Ctrl+Backspace is read as plain Backspace), `0x00` Ctrl+Space, `0x1c..=0x1f` Ctrl+`\`,
//!   `]`, `^`, `_`; `ESC` before a key adds Alt;
//! - CSI and SS3 cursor, editing and function keys with the xterm modifier parameter
//!   (`ESC [ 1 ; 5 A`), `ESC [ Z` as BackTab, and the xterm modifyOtherKeys form
//!   `ESC [ 27 ; mods ; code ~`;
//! - the kitty keyboard protocol `ESC [ code ; mods : event u` (key releases are dropped, key
//!   repeats are reported as presses), and the answer to its query `ESC [ ? flags u`;
//! - SGR mouse reports `ESC [ < b ; x ; y M|m` (press, release, drag, move, wheel);
//! - bracketed paste `ESC [ 200 ~ ... ESC [ 201 ~` as one [`Event::Paste`] whatever the text
//!   contains (embedded escape sequences stay text), with `\r\n` and `\r` turned into `\n`;
//! - focus in and out (`ESC [ I`, `ESC [ O`);
//! - replies: cursor position (`ESC [ row ; col R`), the OSC 10 and OSC 11 colour answers
//!   (BEL or ST terminated, `rgb:` and `#` forms), primary device attributes (`ESC [ ? ... c`).
//!
//! Everything else that is well formed (other CSI and OSC sequences) is consumed and
//! dropped; a malformed sequence is dropped up to the byte that broke it.

use std::time::Duration;

use crate::event::{Event, KeyCode, KeyEvent, Mods, MouseButton, MouseEvent, MouseKind, Reply};

/// How long the caller should wait after a lone `ESC` before calling [`Decoder::flush`].
pub const ESCAPE_TIMEOUT: Duration = Duration::from_millis(30);

/// Longest CSI sequence (parameters included) the decoder buffers before dropping it.
const MAX_CSI: usize = 256;
/// Longest OSC string the decoder buffers before dropping it.
const MAX_STRING: usize = 4096;
/// A paste longer than this is delivered in several [`Event::Paste`] events.
const MAX_PASTE: usize = 16 * 1024 * 1024;

const PASTE_END: &[u8] = b"\x1b[201~";

/// Incremental input decoder; see the module documentation.
#[derive(Debug, Default)]
pub struct Decoder {
    /// Bytes not consumed yet: an incomplete sequence, or the held-back start of a paste end.
    buf: Vec<u8>,
    /// The text of a bracketed paste in progress.
    paste: Option<Vec<u8>>,
    /// True once a paste in progress has already been delivered in part.
    paste_split: bool,
    expect_cursor_report: bool,
}

/// What one parsing step found at the front of the buffer.
enum Parsed {
    /// More bytes are needed.
    Incomplete,
    /// Consume this many bytes, produce nothing.
    Skip(usize),
    /// Consume this many bytes, produce the event.
    Event(usize, Event),
    /// Consume this many bytes and switch to paste mode.
    PasteStart(usize),
}

impl Decoder {
    /// A decoder with nothing buffered.
    pub fn new() -> Decoder {
        Decoder::default()
    }

    /// Declares whether a cursor position query is outstanding. `ESC [ 1 ; n R` is both a
    /// cursor position report (row 1) and the xterm encoding of F3 with modifiers; while a query
    /// is outstanding it is read as the report, otherwise as the key. Reports with another row
    /// are always reports.
    pub fn expect_cursor_report(&mut self, expecting: bool) {
        self.expect_cursor_report = expecting;
    }

    /// True when bytes are buffered that may still become an event, so the caller should call
    /// [`Decoder::flush`] after [`ESCAPE_TIMEOUT`] without further input. False inside a paste:
    /// a paste ends only with its end marker.
    pub fn has_pending(&self) -> bool {
        self.paste.is_none() && !self.buf.is_empty()
    }

    /// Feeds bytes and returns the events completed by them.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event> {
        self.buf.extend_from_slice(bytes);
        let mut events = Vec::new();
        let mut pos = 0usize;
        loop {
            if let Some(text) = self.paste.as_mut() {
                let rest = &self.buf[pos..];
                if let Some(at) = find(rest, PASTE_END) {
                    text.extend_from_slice(&rest[..at]);
                    pos += at + PASTE_END.len();
                    let text = self.paste.take().unwrap_or_default();
                    if !(self.paste_split && text.is_empty()) {
                        events.push(Event::Paste(paste_text(&text)));
                    }
                    self.paste_split = false;
                    continue;
                }
                let held = partial_suffix(rest, PASTE_END);
                text.extend_from_slice(&rest[..rest.len() - held]);
                pos = self.buf.len() - held;
                if text.len() >= MAX_PASTE {
                    let text = std::mem::take(text);
                    events.push(Event::Paste(paste_text(&text)));
                    self.paste_split = true;
                }
                break;
            }
            if pos >= self.buf.len() {
                break;
            }
            match parse_one(&self.buf[pos..], self.expect_cursor_report) {
                Parsed::Incomplete => break,
                Parsed::Skip(n) => pos += n,
                Parsed::Event(n, event) => {
                    pos += n;
                    events.push(event);
                }
                Parsed::PasteStart(n) => {
                    pos += n;
                    self.paste = Some(Vec::new());
                    self.paste_split = false;
                }
            }
        }
        self.buf.drain(..pos);
        events
    }

    /// Resolves what is buffered after an input pause (the escape timeout): a lone `ESC` is the
    /// Escape key, `ESC ESC` is two, `ESC [` and `ESC O` are Alt plus that character; any other
    /// unfinished sequence is dropped. Does nothing inside a paste.
    pub fn flush(&mut self) -> Vec<Event> {
        if self.paste.is_some() {
            return Vec::new();
        }
        let pending = std::mem::take(&mut self.buf);
        match pending.as_slice() {
            [0x1b] => vec![key(KeyCode::Esc, Mods::NONE)],
            [0x1b, 0x1b] => vec![key(KeyCode::Esc, Mods::NONE), key(KeyCode::Esc, Mods::NONE)],
            [0x1b, c @ (b'[' | b'O' | b']')] => {
                vec![key(KeyCode::Char(char::from(*c)), Mods::ALT)]
            }
            _ => Vec::new(),
        }
    }
}

fn key(code: KeyCode, mods: Mods) -> Event {
    Event::Key(KeyEvent { code, mods })
}

/// Position of the first occurrence of `needle`, which must start with a byte that is rare in
/// text (the pasted text is scanned for that byte first).
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    let first = *needle.first()?;
    let mut from = 0usize;
    while let Some(offset) = haystack[from..].iter().position(|&c| c == first) {
        let at = from + offset;
        if haystack[at..].starts_with(needle) {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// Length of the longest suffix of `data` that is a proper prefix of `marker`.
fn partial_suffix(data: &[u8], marker: &[u8]) -> usize {
    (1..marker.len().min(data.len() + 1))
        .rev()
        .find(|&len| data.ends_with(&marker[..len]))
        .unwrap_or(0)
}

/// Lossy UTF-8 with `\r\n` and `\r` turned into `\n`.
fn paste_text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    if !text.contains('\r') {
        return text.into_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// Parses the first event of `b` (never empty).
fn parse_one(b: &[u8], cpr: bool) -> Parsed {
    match b[0] {
        0x1b => parse_escape(b, cpr),
        0x00..=0x1f | 0x7f => Parsed::Event(1, control_key(b[0])),
        0x20..=0x7e => Parsed::Event(1, key(KeyCode::Char(char::from(b[0])), Mods::NONE)),
        _ => parse_utf8(b),
    }
}

fn control_key(byte: u8) -> Event {
    match byte {
        0x00 => key(KeyCode::Char(' '), Mods::CTRL),
        0x08 | 0x7f => key(KeyCode::Backspace, Mods::NONE),
        0x09 => key(KeyCode::Tab, Mods::NONE),
        0x0d => key(KeyCode::Enter, Mods::NONE),
        0x01..=0x1a => key(KeyCode::Char(char::from(byte + 0x60)), Mods::CTRL),
        _ => key(KeyCode::Char(char::from(byte + 0x40)), Mods::CTRL),
    }
}

fn replacement() -> Event {
    key(KeyCode::Char('\u{FFFD}'), Mods::NONE)
}

fn parse_utf8(b: &[u8]) -> Parsed {
    let need = match b[0] {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return Parsed::Event(1, replacement()),
    };
    if b.len() < need {
        // Wait only while the bytes seen so far can still be a valid prefix.
        return match std::str::from_utf8(b) {
            Err(error) if error.error_len().is_some() => Parsed::Event(1, replacement()),
            _ => Parsed::Incomplete,
        };
    }
    match std::str::from_utf8(&b[..need]) {
        Ok(text) => match text.chars().next() {
            Some(c) => Parsed::Event(need, key(KeyCode::Char(c), Mods::NONE)),
            None => Parsed::Skip(need),
        },
        Err(_) => Parsed::Event(1, replacement()),
    }
}

/// Adds `extra` to the consumed length of a parsing result and `ALT` to a key event.
fn with_alt(parsed: Parsed, extra: usize) -> Parsed {
    match parsed {
        Parsed::Event(n, Event::Key(mut k)) => {
            k.mods |= Mods::ALT;
            Parsed::Event(n + extra, Event::Key(k))
        }
        Parsed::Event(n, event) => Parsed::Event(n + extra, event),
        Parsed::Skip(n) => Parsed::Skip(n + extra),
        Parsed::PasteStart(n) => Parsed::PasteStart(n + extra),
        Parsed::Incomplete => Parsed::Incomplete,
    }
}

fn parse_escape(b: &[u8], cpr: bool) -> Parsed {
    if b.len() == 1 {
        return Parsed::Incomplete;
    }
    match b[1] {
        b'[' => parse_csi(b, cpr),
        b'O' => parse_ss3(b),
        // An OSC reply starts with a number; any other `ESC ]` is Alt+].
        b']' => match b.get(2) {
            None => Parsed::Incomplete,
            Some(c) if c.is_ascii_digit() => parse_osc(b),
            Some(_) => with_alt(parse_one(&b[1..], cpr), 1),
        },
        0x1b => {
            if b.len() == 2 {
                return Parsed::Incomplete;
            }
            if matches!(b[2], b'[' | b'O') {
                // Alt held with a CSI or SS3 key (an ESC-prefixed sequence).
                with_alt(parse_escape(&b[1..], cpr), 1)
            } else {
                Parsed::Event(1, key(KeyCode::Esc, Mods::NONE))
            }
        }
        _ => with_alt(parse_one(&b[1..], cpr), 1),
    }
}

/// Splits CSI parameters into `;` fields of `:` subfields (missing numbers are 0, huge ones
/// saturate).
fn split_params(bytes: &[u8]) -> Vec<Vec<u32>> {
    let mut fields = Vec::new();
    for field in bytes.split(|&c| c == b';') {
        let subs = field
            .split(|&c| c == b':')
            .map(|sub| {
                sub.iter().fold(0u32, |acc, &d| {
                    acc.saturating_mul(10).saturating_add(u32::from(d - b'0'))
                })
            })
            .collect();
        fields.push(subs);
    }
    fields
}

fn param(params: &[Vec<u32>], index: usize) -> u32 {
    params
        .get(index)
        .and_then(|field| field.first())
        .copied()
        .unwrap_or(0)
}

fn parse_csi(b: &[u8], cpr: bool) -> Parsed {
    // b = ESC [ params... final
    let mut i = 2usize;
    let mut intermediate = false;
    loop {
        if i - 2 >= MAX_CSI {
            return Parsed::Skip(i);
        }
        let Some(&c) = b.get(i) else {
            return Parsed::Incomplete;
        };
        match c {
            0x30..=0x3f => {}
            0x20..=0x2f => intermediate = true,
            0x40..=0x7e => break,
            _ => return Parsed::Skip(i),
        }
        i += 1;
    }
    let final_byte = b[i];
    let consumed = i + 1;
    let mut body = &b[2..i];
    let marker = match body.first() {
        Some(&m @ (b'<' | b'=' | b'>' | b'?')) => {
            body = &body[1..];
            Some(m)
        }
        _ => None,
    };
    if intermediate || body.iter().any(|c| !matches!(c, b'0'..=b'9' | b';' | b':')) {
        return Parsed::Skip(consumed);
    }
    let params = split_params(body);
    match csi_event(marker, &params, final_byte, cpr) {
        Csi::Event(event) => Parsed::Event(consumed, event),
        Csi::PasteStart => Parsed::PasteStart(consumed),
        Csi::Ignore => Parsed::Skip(consumed),
    }
}

enum Csi {
    Event(Event),
    PasteStart,
    Ignore,
}

/// Modifiers and event type from a `mods[:event]` field.
fn mods_and_event(params: &[Vec<u32>], index: usize) -> (Mods, u32) {
    match params.get(index) {
        Some(field) => {
            let mods = Mods::from_csi_param(field.first().copied().unwrap_or(1));
            (mods, field.get(1).copied().filter(|&e| e != 0).unwrap_or(1))
        }
        None => (Mods::NONE, 1),
    }
}

fn csi_event(marker: Option<u8>, params: &[Vec<u32>], final_byte: u8, cpr: bool) -> Csi {
    match (marker, final_byte) {
        (Some(b'<'), b'M' | b'm') => mouse(params, final_byte == b'm'),
        (Some(b'?'), b'u') => Csi::Event(Event::Reply(Reply::KittyKeyboard(param(params, 0)))),
        (Some(b'?'), b'c') => Csi::Event(Event::Reply(Reply::DeviceAttributes)),
        (Some(_), _) => Csi::Ignore,
        (None, b'I') if params.len() <= 1 && param(params, 0) == 0 => {
            Csi::Event(Event::Focus(true))
        }
        (None, b'O') if params.len() <= 1 && param(params, 0) == 0 => {
            Csi::Event(Event::Focus(false))
        }
        (None, b'R') => {
            let (row, col) = (param(params, 0), param(params, 1));
            // `ESC [ 1 ; m R` with a modifier-like column is F3, unless a report is expected.
            let modified_f3 = row == 1 && (2..=16).contains(&col);
            if params.len() < 2 || (modified_f3 && !cpr) {
                csi_key(params, KeyCode::F(3))
            } else if row >= 1 && col >= 1 {
                Csi::Event(Event::Reply(Reply::CursorPosition {
                    x: to_zero_based(col),
                    y: to_zero_based(row),
                }))
            } else {
                Csi::Ignore
            }
        }
        (None, b'A') => csi_key(params, KeyCode::Up),
        (None, b'B') => csi_key(params, KeyCode::Down),
        (None, b'C') => csi_key(params, KeyCode::Right),
        (None, b'D') => csi_key(params, KeyCode::Left),
        (None, b'H') => csi_key(params, KeyCode::Home),
        (None, b'F') => csi_key(params, KeyCode::End),
        (None, b'P') => csi_key(params, KeyCode::F(1)),
        (None, b'Q') => csi_key(params, KeyCode::F(2)),
        (None, b'S') => csi_key(params, KeyCode::F(4)),
        (None, b'Z') => {
            let (mods, event) = mods_and_event(params, 1);
            if event == 3 {
                Csi::Ignore
            } else {
                Csi::Event(key(KeyCode::BackTab, mods.without(Mods::SHIFT)))
            }
        }
        (None, b'~') => tilde_key(params),
        (None, b'u') => kitty_key(params),
        _ => Csi::Ignore,
    }
}

/// A key of the `ESC [ 1 ; mods:event X` family.
fn csi_key(params: &[Vec<u32>], code: KeyCode) -> Csi {
    let (mods, event) = mods_and_event(params, 1);
    if event == 3 {
        return Csi::Ignore;
    }
    Csi::Event(key(code, mods))
}

fn to_zero_based(value: u32) -> u16 {
    u16::try_from(value.saturating_sub(1)).unwrap_or(u16::MAX)
}

fn tilde_key(params: &[Vec<u32>]) -> Csi {
    let code = param(params, 0);
    let (mods, event) = mods_and_event(params, 1);
    if event == 3 {
        return Csi::Ignore;
    }
    let key_code = match code {
        1 | 7 => KeyCode::Home,
        2 => KeyCode::Insert,
        3 => KeyCode::Delete,
        4 | 8 => KeyCode::End,
        5 => KeyCode::PageUp,
        6 => KeyCode::PageDown,
        11..=15 => KeyCode::F((code - 10) as u8),
        17..=21 => KeyCode::F((code - 11) as u8),
        23..=26 => KeyCode::F((code - 12) as u8),
        28 | 29 => KeyCode::F((code - 13) as u8),
        31..=34 => KeyCode::F((code - 14) as u8),
        27 => {
            // xterm modifyOtherKeys: ESC [ 27 ; mods ; code ~
            let mods = Mods::from_csi_param(param(params, 1));
            return match key_from_code(param(params, 2), mods) {
                Some(event) => Csi::Event(Event::Key(event)),
                None => Csi::Ignore,
            };
        }
        200 => return Csi::PasteStart,
        _ => return Csi::Ignore,
    };
    Csi::Event(key(key_code, mods))
}

fn kitty_key(params: &[Vec<u32>]) -> Csi {
    let (mods, event) = mods_and_event(params, 1);
    if event == 3 {
        return Csi::Ignore;
    }
    match key_from_code(param(params, 0), mods) {
        Some(event) => Csi::Event(Event::Key(event)),
        None => Csi::Ignore,
    }
}

/// The key a kitty keyboard protocol (or modifyOtherKeys) code point stands for.
fn key_from_code(code: u32, mods: Mods) -> Option<KeyEvent> {
    let plain = |code: KeyCode| Some(KeyEvent { code, mods });
    match code {
        9 if mods.contains(Mods::SHIFT) => Some(KeyEvent {
            code: KeyCode::BackTab,
            mods: mods.without(Mods::SHIFT),
        }),
        9 => plain(KeyCode::Tab),
        13 | 57414 => plain(KeyCode::Enter),
        27 => plain(KeyCode::Esc),
        8 | 127 => plain(KeyCode::Backspace),
        57376..=57398 => plain(KeyCode::F((13 + (code - 57376)) as u8)),
        57399..=57408 => plain(KeyCode::Char(char::from(b'0' + (code - 57399) as u8))),
        57409 => plain(KeyCode::Char('.')),
        57410 => plain(KeyCode::Char('/')),
        57411 => plain(KeyCode::Char('*')),
        57412 => plain(KeyCode::Char('-')),
        57413 => plain(KeyCode::Char('+')),
        57415 => plain(KeyCode::Char('=')),
        57416 => plain(KeyCode::Char(',')),
        57417 => plain(KeyCode::Left),
        57418 => plain(KeyCode::Right),
        57419 => plain(KeyCode::Up),
        57420 => plain(KeyCode::Down),
        57421 => plain(KeyCode::PageUp),
        57422 => plain(KeyCode::PageDown),
        57423 => plain(KeyCode::Home),
        57424 => plain(KeyCode::End),
        57425 => plain(KeyCode::Insert),
        57426 => plain(KeyCode::Delete),
        // Other private-use code points are lock keys, media keys and bare modifiers.
        57344..=63743 => None,
        _ => {
            let c = char::from_u32(code).filter(|c| !c.is_control())?;
            Some(shifted_char(c, mods))
        }
    }
}

/// A character key with `SHIFT` folded into the character when it has a one-character upper
/// case form, so that the legacy and the kitty encoding of Shift+a agree.
fn shifted_char(c: char, mods: Mods) -> KeyEvent {
    if mods.contains(Mods::SHIFT) {
        let mut upper = c.to_uppercase();
        if let (Some(u), None) = (upper.next(), upper.next())
            && u != c
        {
            return KeyEvent {
                code: KeyCode::Char(u),
                mods: mods.without(Mods::SHIFT),
            };
        }
    }
    KeyEvent {
        code: KeyCode::Char(c),
        mods,
    }
}

fn mouse(params: &[Vec<u32>], release: bool) -> Csi {
    if params.len() != 3 {
        return Csi::Ignore;
    }
    let bits = param(params, 0);
    if bits >= 128 {
        return Csi::Ignore;
    }
    let mut mods = Mods::NONE;
    if bits & 4 != 0 {
        mods |= Mods::SHIFT;
    }
    if bits & 8 != 0 {
        mods |= Mods::ALT;
    }
    if bits & 16 != 0 {
        mods |= Mods::CTRL;
    }
    let button = match bits & 3 {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Middle),
        2 => Some(MouseButton::Right),
        _ => None,
    };
    let kind = if bits & 64 != 0 {
        if release {
            return Csi::Ignore;
        }
        match bits & 3 {
            0 => MouseKind::ScrollUp,
            1 => MouseKind::ScrollDown,
            2 => MouseKind::ScrollLeft,
            _ => MouseKind::ScrollRight,
        }
    } else if bits & 32 != 0 {
        match button {
            Some(button) => MouseKind::Drag(button),
            None => MouseKind::Move,
        }
    } else {
        match (button, release) {
            (Some(button), false) => MouseKind::Down(button),
            (Some(button), true) => MouseKind::Up(button),
            (None, _) => return Csi::Ignore,
        }
    };
    Csi::Event(Event::Mouse(MouseEvent {
        kind,
        x: to_zero_based(param(params, 1)),
        y: to_zero_based(param(params, 2)),
        mods,
    }))
}

/// SS3 sequences: `ESC O [modifier] final` for cursor keys, Home, End and F1 to F4, and
/// `ESC O M`, which Konsole's default key table sends for Shift+Return (it is reported as
/// Enter with `SHIFT`). The other application
/// keypad finals are not decoded (the terminal is never put in application keypad mode), so
/// `ESC O` followed by anything else is Alt+O and the following byte is read on its own.
fn parse_ss3(b: &[u8]) -> Parsed {
    let alt_o = Parsed::Event(2, key(KeyCode::Char('O'), Mods::ALT));
    let mut i = 2usize;
    let mut modifier = 0u32;
    loop {
        let Some(&c) = b.get(i) else {
            return Parsed::Incomplete;
        };
        match c {
            b'0'..=b'9' if i < 8 => modifier = modifier * 10 + u32::from(c - b'0'),
            b'A'..=b'D' | b'F' | b'H' | b'M' | b'P'..=b'S' => break,
            _ => return alt_o,
        }
        i += 1;
    }
    if b[i] == b'M' {
        // The keypad Enter of application keypad mode uses the same bytes; that mode is never
        // switched on here, so on this side `ESC O M` can only be Konsole's Shift+Return.
        let mods = Mods::from_csi_param(modifier) | Mods::SHIFT;
        return Parsed::Event(i + 1, key(KeyCode::Enter, mods));
    }
    let code = match b[i] {
        b'A' => KeyCode::Up,
        b'B' => KeyCode::Down,
        b'C' => KeyCode::Right,
        b'D' => KeyCode::Left,
        b'F' => KeyCode::End,
        b'H' => KeyCode::Home,
        b'P' => KeyCode::F(1),
        b'Q' => KeyCode::F(2),
        b'R' => KeyCode::F(3),
        _ => KeyCode::F(4),
    };
    Parsed::Event(i + 1, key(code, Mods::from_csi_param(modifier)))
}

/// Where an OSC string (`ESC ] digit ... BEL` or `... ESC \`) ends.
enum StringEnd {
    /// The terminator was found: the payload is `b[2..payload_end]`, `total` bytes are used.
    Done { payload_end: usize, total: usize },
    /// The terminator has not arrived yet.
    More,
    /// The string is too long or was broken by an escape sequence: drop this many bytes.
    Abort(usize),
}

/// Finds the end of an OSC string: ST (`ESC \`) or BEL. An escape that does not form ST breaks
/// the string, as does a string longer than [`MAX_STRING`].
fn string_end(b: &[u8]) -> StringEnd {
    let mut i = 2usize;
    loop {
        if i - 2 >= MAX_STRING {
            return StringEnd::Abort(i);
        }
        let Some(&c) = b.get(i) else {
            return StringEnd::More;
        };
        match c {
            0x07 => {
                return StringEnd::Done {
                    payload_end: i,
                    total: i + 1,
                };
            }
            0x1b => {
                return match b.get(i + 1) {
                    Some(b'\\') => StringEnd::Done {
                        payload_end: i,
                        total: i + 2,
                    },
                    Some(_) => StringEnd::Abort(i),
                    None => StringEnd::More,
                };
            }
            _ => i += 1,
        }
    }
}

fn parse_osc(b: &[u8]) -> Parsed {
    match string_end(b) {
        StringEnd::Done { payload_end, total } => match osc_reply(&b[2..payload_end]) {
            Some(reply) => Parsed::Event(total, Event::Reply(reply)),
            None => Parsed::Skip(total),
        },
        StringEnd::Abort(skip) => Parsed::Skip(skip),
        StringEnd::More => Parsed::Incomplete,
    }
}

fn osc_reply(payload: &[u8]) -> Option<Reply> {
    let text = std::str::from_utf8(payload).ok()?;
    let (code, spec) = text.split_once(';')?;
    let (r, g, b) = parse_color_spec(spec)?;
    match code {
        "10" => Some(Reply::Foreground(r, g, b)),
        "11" => Some(Reply::Background(r, g, b)),
        _ => None,
    }
}

/// Parses `rgb:R/G/B` (1 to 4 hex digits per channel) and `#RGB`, `#RRGGBB`, `#RRRGGGBBB`,
/// `#RRRRGGGGBBBB` into 8 bits per channel.
fn parse_color_spec(spec: &str) -> Option<(u8, u8, u8)> {
    fn channel(digits: &str) -> Option<u8> {
        if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(digits, 16).ok()?;
        let max = (1u32 << (4 * digits.len())) - 1;
        Some(((value * 255 + max / 2) / max) as u8)
    }
    if let Some(rest) = spec.strip_prefix("rgb:") {
        let mut parts = rest.split('/');
        let (r, g, b) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        return Some((channel(r)?, channel(g)?, channel(b)?));
    }
    let hex = spec.strip_prefix('#')?;
    if hex.is_empty() || hex.len() % 3 != 0 || !hex.is_ascii() {
        return None;
    }
    let width = hex.len() / 3;
    Some((
        channel(&hex[..width])?,
        channel(&hex[width..2 * width])?,
        channel(&hex[2 * width..])?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: KeyCode, mods: Mods) -> Event {
        key(code, mods)
    }

    fn ch(c: char) -> Event {
        key(KeyCode::Char(c), Mods::NONE)
    }

    fn mouse_event(kind: MouseKind, x: u16, y: u16, mods: Mods) -> Event {
        Event::Mouse(MouseEvent { kind, x, y, mods })
    }

    fn decode(bytes: &[u8]) -> Vec<Event> {
        let mut decoder = Decoder::new();
        let mut events = decoder.feed(bytes);
        events.extend(decoder.flush());
        events
    }

    /// Feeds `bytes` in the given chunking, flushes at the end.
    fn decode_chunks(bytes: &[u8], chunks: &[&[u8]]) -> Vec<Event> {
        assert_eq!(chunks.concat(), bytes);
        let mut decoder = Decoder::new();
        let mut events = Vec::new();
        for chunk in chunks {
            events.extend(decoder.feed(chunk));
        }
        events.extend(decoder.flush());
        events
    }

    /// Asserts `expected` for the whole input, byte by byte, and every two-way split.
    #[track_caller]
    fn expect(bytes: &[u8], expected: &[Event]) {
        assert_eq!(decode(bytes), expected, "whole: {bytes:?}");
        let singles: Vec<&[u8]> = bytes.chunks(1).collect();
        assert_eq!(
            decode_chunks(bytes, &singles),
            expected,
            "byte by byte: {bytes:?}"
        );
        for at in 1..bytes.len() {
            let (head, tail) = bytes.split_at(at);
            assert_eq!(
                decode_chunks(bytes, &[head, tail]),
                expected,
                "split at {at}: {bytes:?}"
            );
        }
    }

    #[test]
    fn printable_ascii_and_utf8_text() {
        expect(b"abc", &[ch('a'), ch('b'), ch('c')]);
        expect(b" ~", &[ch(' '), ch('~')]);
        expect(
            "\u{e9}\u{20ac}\u{1F600}".as_bytes(),
            &[ch('\u{e9}'), ch('\u{20ac}'), ch('\u{1F600}')],
        );
        expect(
            "\u{6F22}\u{5B57}".as_bytes(),
            &[ch('\u{6F22}'), ch('\u{5B57}')],
        );
    }

    #[test]
    fn invalid_utf8_becomes_replacement_characters() {
        expect(&[0x80], &[ch('\u{FFFD}')]);
        expect(&[0xFF, b'a'], &[ch('\u{FFFD}'), ch('a')]);
        // A lead byte followed by a non-continuation byte.
        expect(&[0xE2, b'a'], &[ch('\u{FFFD}'), ch('a')]);
        // An unfinished character at the end is dropped by flush.
        let mut decoder = Decoder::new();
        assert!(decoder.feed(&[0xE2, 0x82]).is_empty());
        assert!(decoder.has_pending());
        assert!(decoder.flush().is_empty());
        assert!(!decoder.has_pending());
    }

    #[test]
    fn control_keys() {
        expect(&[0x01], &[k(KeyCode::Char('a'), Mods::CTRL)]);
        expect(&[0x03], &[KeyEvent::ctrl('c')].map(Event::Key));
        expect(&[0x1a], &[k(KeyCode::Char('z'), Mods::CTRL)]);
        expect(&[0x0d], &[k(KeyCode::Enter, Mods::NONE)]);
        expect(&[0x0a], &[k(KeyCode::Char('j'), Mods::CTRL)]);
        expect(&[0x09], &[k(KeyCode::Tab, Mods::NONE)]);
        expect(&[0x7f], &[k(KeyCode::Backspace, Mods::NONE)]);
        expect(&[0x08], &[k(KeyCode::Backspace, Mods::NONE)]);
        expect(&[0x00], &[k(KeyCode::Char(' '), Mods::CTRL)]);
        expect(&[0x1c], &[k(KeyCode::Char('\\'), Mods::CTRL)]);
        expect(&[0x1d], &[k(KeyCode::Char(']'), Mods::CTRL)]);
        expect(&[0x1f], &[k(KeyCode::Char('_'), Mods::CTRL)]);
    }

    #[test]
    fn escape_alone_waits_for_the_flush() {
        let mut decoder = Decoder::new();
        assert!(decoder.feed(&[0x1b]).is_empty());
        assert!(decoder.has_pending());
        assert_eq!(decoder.flush(), vec![k(KeyCode::Esc, Mods::NONE)]);
        assert!(!decoder.has_pending());
        assert!(decoder.flush().is_empty());
        expect(&[0x1b], &[k(KeyCode::Esc, Mods::NONE)]);
    }

    #[test]
    fn escape_prefix_is_alt() {
        expect(b"\x1bx", &[KeyEvent::alt('x')].map(Event::Key));
        expect(b"\x1bX", &[KeyEvent::alt('X')].map(Event::Key));
        expect(b"\x1b\x7f", &[k(KeyCode::Backspace, Mods::ALT)]);
        expect(b"\x1b\r", &[k(KeyCode::Enter, Mods::ALT)]);
        expect(
            b"\x1b\x01",
            &[k(KeyCode::Char('a'), Mods::CTRL | Mods::ALT)],
        );
        expect(
            "\x1b\u{e9}".as_bytes(),
            &[k(KeyCode::Char('\u{e9}'), Mods::ALT)],
        );
        expect(b"\x1b ", &[k(KeyCode::Char(' '), Mods::ALT)]);
    }

    #[test]
    fn escape_before_string_introducers_is_alt() {
        // ESC P, X, ^ and _ start DCS, SOS, PM and APC strings in the standard, but the
        // terminal is never asked for such a string: they are Alt chords.
        for c in ['P', 'X', '^', '_', ']', 'O'] {
            let bytes = [0x1b, c as u8, b'z'];
            expect(&bytes, &[Event::Key(KeyEvent::alt(c)), ch('z')]);
        }
        expect(b"\x1b]q", &[Event::Key(KeyEvent::alt(']')), ch('q')]);
        let mut decoder = Decoder::new();
        assert!(decoder.feed(b"\x1b]").is_empty());
        assert_eq!(decoder.flush(), vec![Event::Key(KeyEvent::alt(']'))]);
    }

    #[test]
    fn double_escape_is_two_escapes_unless_a_sequence_follows() {
        let esc = k(KeyCode::Esc, Mods::NONE);
        expect(b"\x1b\x1b", &[esc.clone(), esc.clone()]);
        expect(b"\x1b\x1bx", &[esc.clone(), Event::Key(KeyEvent::alt('x'))]);
        expect(b"\x1b\x1b[A", &[k(KeyCode::Up, Mods::ALT)]);
        expect(b"\x1b\x1bOA", &[k(KeyCode::Up, Mods::ALT)]);
        expect(b"\x1b\x1b[1;5A", &[k(KeyCode::Up, Mods::ALT | Mods::CTRL)]);
    }

    #[test]
    fn flush_resolves_unfinished_prefixes() {
        for (bytes, expected) in [
            (&b"\x1b["[..], vec![Event::Key(KeyEvent::alt('['))]),
            (&b"\x1bO"[..], vec![Event::Key(KeyEvent::alt('O'))]),
            (&b"\x1b[1;5"[..], Vec::new()),
            (&b"\x1b]11;rgb:00"[..], Vec::new()),
        ] {
            let mut decoder = Decoder::new();
            assert!(decoder.feed(bytes).is_empty(), "{bytes:?}");
            assert_eq!(decoder.flush(), expected, "{bytes:?}");
            assert!(!decoder.has_pending());
        }
    }

    #[test]
    fn csi_cursor_keys_and_modifiers() {
        expect(b"\x1b[A", &[k(KeyCode::Up, Mods::NONE)]);
        expect(b"\x1b[B", &[k(KeyCode::Down, Mods::NONE)]);
        expect(b"\x1b[C", &[k(KeyCode::Right, Mods::NONE)]);
        expect(b"\x1b[D", &[k(KeyCode::Left, Mods::NONE)]);
        expect(b"\x1b[H", &[k(KeyCode::Home, Mods::NONE)]);
        expect(b"\x1b[F", &[k(KeyCode::End, Mods::NONE)]);
        expect(b"\x1b[1;5A", &[k(KeyCode::Up, Mods::CTRL)]);
        expect(b"\x1b[1;2D", &[k(KeyCode::Left, Mods::SHIFT)]);
        expect(b"\x1b[1;3C", &[k(KeyCode::Right, Mods::ALT)]);
        expect(
            b"\x1b[1;8B",
            &[k(KeyCode::Down, Mods::SHIFT | Mods::ALT | Mods::CTRL)],
        );
        expect(b"\x1b[1;9H", &[k(KeyCode::Home, Mods::SUPER)]);
        expect(b"\x1b[1;5:1A", &[k(KeyCode::Up, Mods::CTRL)]);
        expect(b"\x1b[1;5:2A", &[k(KeyCode::Up, Mods::CTRL)]);
        expect(b"\x1b[1;5:3A", &[]);
    }

    #[test]
    fn csi_editing_and_function_keys() {
        expect(b"\x1b[2~", &[k(KeyCode::Insert, Mods::NONE)]);
        expect(b"\x1b[3~", &[k(KeyCode::Delete, Mods::NONE)]);
        expect(b"\x1b[3;5~", &[k(KeyCode::Delete, Mods::CTRL)]);
        expect(b"\x1b[5~", &[k(KeyCode::PageUp, Mods::NONE)]);
        expect(b"\x1b[6;2~", &[k(KeyCode::PageDown, Mods::SHIFT)]);
        expect(b"\x1b[1~", &[k(KeyCode::Home, Mods::NONE)]);
        expect(b"\x1b[4~", &[k(KeyCode::End, Mods::NONE)]);
        expect(
            b"\x1b[7~\x1b[8~",
            &[k(KeyCode::Home, Mods::NONE), k(KeyCode::End, Mods::NONE)],
        );
        for (code, n) in [
            (11, 1u8),
            (12, 2),
            (13, 3),
            (14, 4),
            (15, 5),
            (17, 6),
            (18, 7),
            (19, 8),
        ] {
            expect(
                format!("\x1b[{code}~").as_bytes(),
                &[k(KeyCode::F(n), Mods::NONE)],
            );
        }
        for (code, n) in [
            (20, 9u8),
            (21, 10),
            (23, 11),
            (24, 12),
            (25, 13),
            (26, 14),
            (28, 15),
        ] {
            expect(
                format!("\x1b[{code}~").as_bytes(),
                &[k(KeyCode::F(n), Mods::NONE)],
            );
        }
        expect(b"\x1b[24;5~", &[k(KeyCode::F(12), Mods::CTRL)]);
        expect(b"\x1b[1;2P", &[k(KeyCode::F(1), Mods::SHIFT)]);
        expect(b"\x1b[Q", &[k(KeyCode::F(2), Mods::NONE)]);
        expect(b"\x1b[1;5S", &[k(KeyCode::F(4), Mods::CTRL)]);
        expect(b"\x1b[Z", &[k(KeyCode::BackTab, Mods::NONE)]);
        expect(b"\x1b[1;3Z", &[k(KeyCode::BackTab, Mods::ALT)]);
    }

    #[test]
    fn ss3_keys() {
        expect(b"\x1bOA", &[k(KeyCode::Up, Mods::NONE)]);
        expect(b"\x1bOD", &[k(KeyCode::Left, Mods::NONE)]);
        expect(b"\x1bOH", &[k(KeyCode::Home, Mods::NONE)]);
        expect(b"\x1bOF", &[k(KeyCode::End, Mods::NONE)]);
        expect(b"\x1bOP", &[k(KeyCode::F(1), Mods::NONE)]);
        expect(b"\x1bOS", &[k(KeyCode::F(4), Mods::NONE)]);
        expect(b"\x1bO2Q", &[k(KeyCode::F(2), Mods::SHIFT)]);
        expect(b"\x1bO5R", &[k(KeyCode::F(3), Mods::CTRL)]);
        // Application keypad finals are not decoded: Alt+O, then the byte on its own.
        expect(b"\x1bOp", &[k(KeyCode::Char('O'), Mods::ALT), ch('p')]);
        expect(b"\x1bOq", &[k(KeyCode::Char('O'), Mods::ALT), ch('q')]);
        // Konsole's Shift+Return.
        expect(b"\x1bOM", &[k(KeyCode::Enter, Mods::SHIFT)]);
        expect(
            b"a\x1bOMb",
            &[ch('a'), k(KeyCode::Enter, Mods::SHIFT), ch('b')],
        );
        expect(
            b"\x1bO\x03",
            &[
                k(KeyCode::Char('O'), Mods::ALT),
                k(KeyCode::Char('c'), Mods::CTRL),
            ],
        );
        expect(
            b"\x1bO5x",
            &[k(KeyCode::Char('O'), Mods::ALT), ch('5'), ch('x')],
        );
    }

    #[test]
    fn kitty_keyboard_protocol_keys() {
        expect(b"\x1b[97;5u", &[k(KeyCode::Char('a'), Mods::CTRL)]);
        expect(b"\x1b[97;6u", &[k(KeyCode::Char('A'), Mods::CTRL)]);
        expect(b"\x1b[97;3u", &[k(KeyCode::Char('a'), Mods::ALT)]);
        expect(b"\x1b[97u", &[ch('a')]);
        expect(b"\x1b[97;2u", &[ch('A')]);
        expect(b"\x1b[49;2u", &[k(KeyCode::Char('1'), Mods::SHIFT)]);
        expect(b"\x1b[13u", &[k(KeyCode::Enter, Mods::NONE)]);
        expect(b"\x1b[13;2u", &[k(KeyCode::Enter, Mods::SHIFT)]);
        expect(b"\x1b[13;5u", &[k(KeyCode::Enter, Mods::CTRL)]);
        expect(b"\x1b[27u", &[k(KeyCode::Esc, Mods::NONE)]);
        expect(b"\x1b[9u", &[k(KeyCode::Tab, Mods::NONE)]);
        expect(b"\x1b[9;2u", &[k(KeyCode::BackTab, Mods::NONE)]);
        expect(b"\x1b[127u", &[k(KeyCode::Backspace, Mods::NONE)]);
        expect(b"\x1b[127;5u", &[k(KeyCode::Backspace, Mods::CTRL)]);
        expect(b"\x1b[32;5u", &[k(KeyCode::Char(' '), Mods::CTRL)]);
        expect(b"\x1b[228;3u", &[k(KeyCode::Char('\u{e4}'), Mods::ALT)]);
        expect(b"\x1b[97;9u", &[k(KeyCode::Char('a'), Mods::SUPER)]);
        // Lock states in the modifier field do not change the key.
        expect(b"\x1b[97;69u", &[k(KeyCode::Char('a'), Mods::CTRL)]);
        expect(
            b"\x1b[57399u\x1b[57408u\x1b[57414u",
            &[ch('0'), ch('9'), k(KeyCode::Enter, Mods::NONE)],
        );
        expect(b"\x1b[57417u", &[k(KeyCode::Left, Mods::NONE)]);
        expect(b"\x1b[57376u", &[k(KeyCode::F(13), Mods::NONE)]);
        // Alternate-key subfields and text fields are ignored.
        expect(b"\x1b[97:65;2;65u", &[ch('A')]);
    }

    #[test]
    fn kitty_release_dropped_and_repeat_kept() {
        expect(b"\x1b[97;1:3u", &[]);
        expect(b"\x1b[97;5:3u", &[]);
        expect(b"\x1b[97;1:2u", &[ch('a')]);
        expect(b"\x1b[97;5:1u", &[k(KeyCode::Char('a'), Mods::CTRL)]);
        expect(b"\x1b[3;1:3~", &[]);
        expect(b"\x1b[1;1:3A", &[]);
        // Bare modifier and lock keys are not events.
        expect(b"\x1b[57441u\x1b[57358u", &[]);
    }

    #[test]
    fn modify_other_keys_form() {
        expect(b"\x1b[27;5;13~", &[k(KeyCode::Enter, Mods::CTRL)]);
        expect(b"\x1b[27;2;13~", &[k(KeyCode::Enter, Mods::SHIFT)]);
        expect(b"\x1b[27;5;105~", &[k(KeyCode::Char('i'), Mods::CTRL)]);
        expect(
            b"\x1b[27;6;73~",
            &[k(KeyCode::Char('I'), Mods::CTRL | Mods::SHIFT)],
        );
    }

    #[test]
    fn sgr_mouse_reports() {
        let m = mouse_event;
        expect(
            b"\x1b[<0;10;5M",
            &[m(MouseKind::Down(MouseButton::Left), 9, 4, Mods::NONE)],
        );
        expect(
            b"\x1b[<0;10;5m",
            &[m(MouseKind::Up(MouseButton::Left), 9, 4, Mods::NONE)],
        );
        expect(
            b"\x1b[<1;1;1M",
            &[m(MouseKind::Down(MouseButton::Middle), 0, 0, Mods::NONE)],
        );
        expect(
            b"\x1b[<2;100;30M",
            &[m(MouseKind::Down(MouseButton::Right), 99, 29, Mods::NONE)],
        );
        expect(
            b"\x1b[<2;100;30m",
            &[m(MouseKind::Up(MouseButton::Right), 99, 29, Mods::NONE)],
        );
        expect(
            b"\x1b[<32;11;5M",
            &[m(MouseKind::Drag(MouseButton::Left), 10, 4, Mods::NONE)],
        );
        expect(
            b"\x1b[<34;11;5M",
            &[m(MouseKind::Drag(MouseButton::Right), 10, 4, Mods::NONE)],
        );
        expect(b"\x1b[<35;12;6M", &[m(MouseKind::Move, 11, 5, Mods::NONE)]);
        expect(
            b"\x1b[<64;3;3M",
            &[m(MouseKind::ScrollUp, 2, 2, Mods::NONE)],
        );
        expect(
            b"\x1b[<65;3;3M",
            &[m(MouseKind::ScrollDown, 2, 2, Mods::NONE)],
        );
        expect(
            b"\x1b[<66;3;3M",
            &[m(MouseKind::ScrollLeft, 2, 2, Mods::NONE)],
        );
        expect(
            b"\x1b[<67;3;3M",
            &[m(MouseKind::ScrollRight, 2, 2, Mods::NONE)],
        );
        expect(
            b"\x1b[<4;2;2M",
            &[m(MouseKind::Down(MouseButton::Left), 1, 1, Mods::SHIFT)],
        );
        expect(
            b"\x1b[<8;2;2M",
            &[m(MouseKind::Down(MouseButton::Left), 1, 1, Mods::ALT)],
        );
        expect(
            b"\x1b[<16;2;2M",
            &[m(MouseKind::Down(MouseButton::Left), 1, 1, Mods::CTRL)],
        );
        expect(
            b"\x1b[<80;2;2M",
            &[m(MouseKind::ScrollUp, 1, 1, Mods::CTRL)],
        );
        expect(
            b"\x1b[<28;2;2M",
            &[m(
                MouseKind::Down(MouseButton::Left),
                1,
                1,
                Mods::SHIFT | Mods::ALT | Mods::CTRL,
            )],
        );
        // Coordinates beyond u16 saturate; position 0 (invalid) is column 0.
        expect(
            b"\x1b[<0;70000;0M",
            &[m(MouseKind::Down(MouseButton::Left), 65535, 0, Mods::NONE)],
        );
        // Releases of the wheel, extra buttons and wrong parameter counts are dropped.
        expect(b"\x1b[<64;3;3m", &[]);
        expect(b"\x1b[<128;3;3M", &[]);
        expect(b"\x1b[<0;3M", &[]);
        expect(b"\x1b[<3;3;3M", &[]);
    }

    #[test]
    fn several_mouse_reports_in_one_read() {
        let bytes = b"\x1b[<35;1;1M\x1b[<35;2;1M\x1b[<0;2;1M";
        expect(
            bytes,
            &[
                mouse_event(MouseKind::Move, 0, 0, Mods::NONE),
                mouse_event(MouseKind::Move, 1, 0, Mods::NONE),
                mouse_event(MouseKind::Down(MouseButton::Left), 1, 0, Mods::NONE),
            ],
        );
    }

    #[test]
    fn focus_events() {
        expect(b"\x1b[I", &[Event::Focus(true)]);
        expect(b"\x1b[O", &[Event::Focus(false)]);
        expect(b"a\x1b[Ib", &[ch('a'), Event::Focus(true), ch('b')]);
    }

    #[test]
    fn bracketed_paste_is_one_event() {
        expect(b"\x1b[200~hello\x1b[201~", &[Event::Paste("hello".into())]);
        expect(b"\x1b[200~\x1b[201~", &[Event::Paste(String::new())]);
        expect(
            b"x\x1b[200~y\x1b[201~z",
            &[ch('x'), Event::Paste("y".into()), ch('z')],
        );
        expect(
            "\x1b[200~caf\u{e9} \u{6F22}\u{5B57} \u{1F600}\x1b[201~".as_bytes(),
            &[Event::Paste("caf\u{e9} \u{6F22}\u{5B57} \u{1F600}".into())],
        );
        expect(
            b"\x1b[200~one\x1b[201~\x1b[200~two\x1b[201~",
            &[Event::Paste("one".into()), Event::Paste("two".into())],
        );
    }

    #[test]
    fn bracketed_paste_keeps_embedded_escapes_as_text() {
        expect(
            b"\x1b[200~a\x1b[31mb\x1b[0m\x1b[A\x1b]11;?\x07c\x1b[201~",
            &[Event::Paste("a\x1b[31mb\x1b[0m\x1b[A\x1b]11;?\x07c".into())],
        );
        // Prefixes of the end marker inside the text.
        expect(
            b"\x1b[200~a\x1b[20b\x1b[201~",
            &[Event::Paste("a\x1b[20b".into())],
        );
        expect(b"\x1b[200~a\x1b\x1b[201~", &[Event::Paste("a\x1b".into())]);
        expect(
            b"\x1b[200~\x1b[200~\x1b[201~",
            &[Event::Paste("\x1b[200~".into())],
        );
        expect(
            b"\x1b[200~x\x1b[2001~\x1b[201~",
            &[Event::Paste("x\x1b[2001~".into())],
        );
        // Control characters and tabs are kept.
        expect(
            b"\x1b[200~a\tb\x03c\x1b[201~",
            &[Event::Paste("a\tb\u{3}c".into())],
        );
    }

    #[test]
    fn bracketed_paste_normalises_line_breaks() {
        expect(
            b"\x1b[200~a\r\nb\rc\nd\x1b[201~",
            &[Event::Paste("a\nb\nc\nd".into())],
        );
        expect(
            b"\x1b[200~\r\r\n\n\x1b[201~",
            &[Event::Paste("\n\n\n".into())],
        );
    }

    #[test]
    fn paste_in_progress_has_no_pending_flush() {
        let mut decoder = Decoder::new();
        assert!(decoder.feed(b"\x1b[200~abc\x1b").is_empty());
        assert!(!decoder.has_pending());
        assert!(decoder.flush().is_empty());
        let events = decoder.feed(b"[201~");
        assert_eq!(events, vec![Event::Paste("abc".into())]);
        assert!(!decoder.has_pending());
    }

    #[test]
    fn an_unterminated_paste_is_delivered_in_parts() {
        let mut decoder = Decoder::new();
        decoder.feed(b"\x1b[200~");
        let block = vec![b'x'; 1024 * 1024];
        let mut delivered = 0usize;
        let blocks = MAX_PASTE / block.len() + 1;
        for _ in 0..blocks {
            for event in decoder.feed(&block) {
                match event {
                    Event::Paste(text) => delivered += text.len(),
                    other => panic!("unexpected {other:?}"),
                }
            }
        }
        assert_eq!(delivered, MAX_PASTE);
        // The end marker closes the paste; the last part is the remainder only.
        let events = decoder.feed(b"yy\x1b[201~");
        let rest = blocks * block.len() - MAX_PASTE;
        assert_eq!(
            events,
            vec![Event::Paste(format!("{}yy", "x".repeat(rest)))]
        );
        assert!(decoder.feed(b"\x1b[200~\x1b[201~").len() == 1);
    }

    #[test]
    fn colour_replies() {
        expect(
            b"\x1b]11;rgb:1e1e/1e1e/1e1e\x07",
            &[Event::Reply(Reply::Background(30, 30, 30))],
        );
        expect(
            b"\x1b]11;rgb:ffff/0000/8080\x1b\\",
            &[Event::Reply(Reply::Background(255, 0, 128))],
        );
        expect(
            b"\x1b]10;#ff8000\x07",
            &[Event::Reply(Reply::Foreground(255, 128, 0))],
        );
        expect(
            b"\x1b]11;rgb:f/0/8\x07",
            &[Event::Reply(Reply::Background(255, 0, 136))],
        );
        expect(
            b"\x1b]11;rgb:ff/80/00\x07",
            &[Event::Reply(Reply::Background(255, 128, 0))],
        );
        expect(
            b"\x1b]11;#fff\x07",
            &[Event::Reply(Reply::Background(255, 255, 255))],
        );
        expect(
            b"\x1b]11;#ffff00000000\x1b\\",
            &[Event::Reply(Reply::Background(255, 0, 0))],
        );
        // Unknown OSC codes and malformed colours are consumed silently.
        expect(b"\x1b]0;title\x07a", &[ch('a')]);
        expect(b"\x1b]11;rgb:zz/00/00\x07a", &[ch('a')]);
        expect(b"\x1b]11;rgb:00/00\x07a", &[ch('a')]);
        expect(b"\x1b]11;#12345\x07a", &[ch('a')]);
    }

    #[test]
    fn cursor_position_reports_and_the_f3_ambiguity() {
        expect(
            b"\x1b[12;40R",
            &[Event::Reply(Reply::CursorPosition { x: 39, y: 11 })],
        );
        expect(
            b"\x1b[1;1R",
            &[Event::Reply(Reply::CursorPosition { x: 0, y: 0 })],
        );
        // Without an outstanding query row 1 with a modifier-like column is Ctrl+F3.
        expect(b"\x1b[1;5R", &[k(KeyCode::F(3), Mods::CTRL)]);
        expect(b"\x1b[R", &[k(KeyCode::F(3), Mods::NONE)]);
        expect(
            b"\x1b[1;20R",
            &[Event::Reply(Reply::CursorPosition { x: 19, y: 0 })],
        );
        // With a query outstanding it is the report.
        let mut decoder = Decoder::new();
        decoder.expect_cursor_report(true);
        assert_eq!(
            decoder.feed(b"\x1b[1;5R"),
            vec![Event::Reply(Reply::CursorPosition { x: 4, y: 0 })]
        );
        decoder.expect_cursor_report(false);
        assert_eq!(
            decoder.feed(b"\x1b[1;5R"),
            vec![k(KeyCode::F(3), Mods::CTRL)]
        );
    }

    #[test]
    fn kitty_query_and_device_attribute_replies() {
        expect(b"\x1b[?0u", &[Event::Reply(Reply::KittyKeyboard(0))]);
        expect(b"\x1b[?31u", &[Event::Reply(Reply::KittyKeyboard(31))]);
        expect(b"\x1b[?62;4;22c", &[Event::Reply(Reply::DeviceAttributes)]);
        expect(b"\x1b[?6c", &[Event::Reply(Reply::DeviceAttributes)]);
        // A probe batch: kitty answer then the device attributes sentinel.
        expect(
            b"\x1b[?0u\x1b[?64;1;2c",
            &[
                Event::Reply(Reply::KittyKeyboard(0)),
                Event::Reply(Reply::DeviceAttributes),
            ],
        );
    }

    #[test]
    fn unknown_sequences_are_consumed_silently() {
        expect(b"\x1b[99ma", &[ch('a')]);
        expect(b"\x1b[?25$ya", &[ch('a')]);
        expect(b"\x1b[>1;2;3ca", &[ch('a')]);
        expect(b"\x1b[201~a", &[ch('a')]);
        expect(
            b"\x1b[5;1;2;3~a",
            &[k(KeyCode::PageUp, Mods::NONE), ch('a')],
        );
    }

    #[test]
    fn malformed_sequences_do_not_swallow_following_input() {
        // A control byte inside a CSI aborts it; the control byte is read as a key.
        expect(
            b"\x1b[1;\x03a",
            &[k(KeyCode::Char('c'), Mods::CTRL), ch('a')],
        );
        // An ESC inside an OSC aborts it.
        expect(b"\x1b]11;abc\x1b[A", &[k(KeyCode::Up, Mods::NONE)]);
        // Overlong CSI parameters are dropped.
        let mut long = b"\x1b[".to_vec();
        long.extend(std::iter::repeat_n(b'1', 400));
        long.extend_from_slice(b"Aq");
        let events = decode(&long);
        assert_eq!(events.last(), Some(&ch('q')));
        // Huge numbers saturate instead of overflowing.
        expect(
            b"\x1b[99999999999999999999;5A",
            &[k(KeyCode::Up, Mods::CTRL)],
        );
    }

    #[test]
    fn mixed_stream() {
        let input = "hi\x1b[1;5A\u{e9}\x1b[<0;3;4M\x1b[200~p\x1b[201~\x03\x1b[I";
        expect(
            input.as_bytes(),
            &[
                ch('h'),
                ch('i'),
                k(KeyCode::Up, Mods::CTRL),
                ch('\u{e9}'),
                mouse_event(MouseKind::Down(MouseButton::Left), 2, 3, Mods::NONE),
                Event::Paste("p".into()),
                k(KeyCode::Char('c'), Mods::CTRL),
                Event::Focus(true),
            ],
        );
    }

    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }
    }

    #[test]
    fn random_bytes_decode_the_same_in_every_chunking() {
        const ALPHABET: &[u8] = b"\x1b\x1b\x1b[[[OO]P\\<;;:0123456789MmuARZ~cI \
            \x07\x7f\x03\xe2\x82\xac\xc3\xa9\xff\x80";
        let mut rng = Lcg(0xC0FF_EE11);
        for round in 0..400 {
            let len = (rng.next() % 60) as usize;
            let bytes: Vec<u8> = (0..len)
                .map(|_| ALPHABET[(rng.next() as usize) % ALPHABET.len()])
                .collect();
            let whole = decode(&bytes);
            // Random chunking.
            let mut chunks: Vec<&[u8]> = Vec::new();
            let mut at = 0;
            while at < bytes.len() {
                let take = 1 + (rng.next() as usize) % 5;
                let end = (at + take).min(bytes.len());
                chunks.push(&bytes[at..end]);
                at = end;
            }
            assert_eq!(
                decode_chunks(&bytes, &chunks),
                whole,
                "round {round}: {bytes:?}"
            );
            let singles: Vec<&[u8]> = bytes.chunks(1).collect();
            assert_eq!(
                decode_chunks(&bytes, &singles),
                whole,
                "round {round}: {bytes:?}"
            );
        }
    }

    #[test]
    fn random_pastes_decode_the_same_in_every_chunking() {
        const TEXT: &[u8] = b"\x1b[201~ab\r\n\xc3\xa9";
        let mut rng = Lcg(77);
        for round in 0..200 {
            let mut bytes = b"\x1b[200~".to_vec();
            for _ in 0..(rng.next() % 30) {
                bytes.push(TEXT[(rng.next() as usize) % TEXT.len()]);
            }
            let whole = decode(&bytes);
            let singles: Vec<&[u8]> = bytes.chunks(1).collect();
            assert_eq!(
                decode_chunks(&bytes, &singles),
                whole,
                "round {round}: {bytes:?}"
            );
            let mut closed = bytes.clone();
            closed.extend_from_slice(b"\x1b[201~z");
            let events = decode(&closed);
            let singles: Vec<&[u8]> = closed.chunks(1).collect();
            assert_eq!(
                decode_chunks(&closed, &singles),
                events,
                "closed round {round}"
            );
            assert_eq!(
                events.last(),
                Some(&ch('z')),
                "closed round {round}: {closed:?}"
            );
        }
    }
}
