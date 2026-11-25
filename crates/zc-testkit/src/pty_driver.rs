//! A terminal for tests: [`Screen`] is a model of what a terminal shows after it has been fed the
//! bytes a full-screen program writes, and [`PtyDriver`] runs a real program on a pseudo-terminal
//! and feeds its output into a `Screen`.
//!
//! `Screen` understands: printable text in UTF-8 (fed in any chunking; invalid bytes become
//! U+FFFD), wide, zero-width and combining characters (a width table that approximates Unicode
//! East Asian Width, see [`char_width`]), ZWJ sequences, emoji variation selectors and flags,
//! C0 controls (CR, LF, BS, HT, VT, FF, BEL), cursor addressing (CUP/HVP, CUU/CUD/CUF/CUB,
//! CNL/CPL, CHA/HPA, VPA, HPR/VPR, tab stops with HTS/TBC/CHT/CBT, save and restore with ESC 7/8
//! and CSI s/u), SGR (attributes, 16, 256 and true colours, in both the `;` and `:` forms),
//! erase in line and in display (with the current background colour, as xterm does), ECH, ICH,
//! DCH, IL, DL, SU, SD, scroll regions (DECSTBM), IND, NEL, RI, autowrap (with the deferred wrap
//! of a real terminal), origin mode, insert mode, the alternate screen (47, 1047, 1048, 1049),
//! cursor visibility, window titles (OSC 0 and 2), and it tracks which input modes the program
//! switched on (application cursor keys, bracketed paste, focus reporting, mouse reporting,
//! synchronized output). OSC and DCS strings that it does not interpret are skipped. It answers
//! the queries a program may send (DSR 5 and 6, DA1, OSC 10 and 11): the answers collect in
//! [`Screen::take_replies`], and `PtyDriver` types them back to the child.
//!
//! Not modelled: character sets (`ESC ( 0` line drawing), reflow of text on resize, double-width
//! and double-height lines, sixel and other graphics.

use std::collections::VecDeque;
use std::fmt::{self, Write as _};
use std::time::{Duration, Instant};

use zc_rt::child::{ChildExit, ChildSpec};
use zc_rt::pty::Pty;
use zc_rt::{CancelReason, CancelToken, RtError, RtResult};

const MAX_SCROLLBACK: usize = 10_000;
const MAX_OSC_BYTES: usize = 4096;
const MAX_CSI_BYTES: usize = 256;
const MAX_PARAM: u32 = 65_535;

/// A colour of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Color {
    /// The terminal's default foreground or background.
    #[default]
    Default,
    /// An entry of the 256-colour palette (0 to 7 normal, 8 to 15 bright).
    Indexed(u8),
    /// A 24-bit colour.
    Rgb(u8, u8, u8),
}

/// The attribute bits of a cell (bold, dim, italic, underline, blink, reverse, hidden, strike).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Attrs(pub u16);

impl Attrs {
    /// Bold or increased intensity.
    pub const BOLD: Attrs = Attrs(1);
    /// Dim or faint.
    pub const DIM: Attrs = Attrs(1 << 1);
    /// Italic.
    pub const ITALIC: Attrs = Attrs(1 << 2);
    /// Underline (any underline style).
    pub const UNDERLINE: Attrs = Attrs(1 << 3);
    /// Blink.
    pub const BLINK: Attrs = Attrs(1 << 4);
    /// Foreground and background swapped.
    pub const REVERSE: Attrs = Attrs(1 << 5);
    /// Hidden text.
    pub const HIDDEN: Attrs = Attrs(1 << 6);
    /// Strike-through.
    pub const STRIKE: Attrs = Attrs(1 << 7);

    const NAMES: [(Attrs, &'static str); 8] = [
        (Attrs::BOLD, "bold"),
        (Attrs::DIM, "dim"),
        (Attrs::ITALIC, "italic"),
        (Attrs::UNDERLINE, "underline"),
        (Attrs::BLINK, "blink"),
        (Attrs::REVERSE, "reverse"),
        (Attrs::HIDDEN, "hidden"),
        (Attrs::STRIKE, "strike"),
    ];

    /// True when every bit of `other` is set.
    pub fn contains(self, other: Attrs) -> bool {
        self.0 & other.0 == other.0
    }

    fn insert(&mut self, other: Attrs) {
        self.0 |= other.0;
    }

    fn remove(&mut self, other: Attrs) {
        self.0 &= !other.0;
    }

    /// The names of the set bits, in a fixed order.
    pub fn names(self) -> Vec<&'static str> {
        Attrs::NAMES
            .iter()
            .filter(|(bit, _)| self.contains(*bit))
            .map(|(_, name)| *name)
            .collect()
    }
}

impl std::ops::BitOr for Attrs {
    type Output = Attrs;

    fn bitor(self, rhs: Attrs) -> Attrs {
        Attrs(self.0 | rhs.0)
    }
}

/// The colours and attributes of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    /// Foreground colour.
    pub fg: Color,
    /// Background colour.
    pub bg: Color,
    /// Attribute bits.
    pub attrs: Attrs,
}

impl Style {
    /// True for the default style (no attributes, default colours).
    pub fn is_default(&self) -> bool {
        *self == Style::default()
    }

    /// A short description such as `bold fg=1 bg=#102030`; empty for the default style.
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = self.attrs.names().into_iter().map(str::to_owned).collect();
        for (label, color) in [("fg", self.fg), ("bg", self.bg)] {
            match color {
                Color::Default => {}
                Color::Indexed(index) => parts.push(format!("{label}={index}")),
                Color::Rgb(r, g, b) => parts.push(format!("{label}=#{r:02x}{g:02x}{b:02x}")),
            }
        }
        parts.join(" ")
    }
}

/// One cell of the screen: a grapheme cluster (empty for a blank cell), its width and its style.
/// The second half of a wide character is a cell of width 0 with no text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// The grapheme cluster shown in the cell; empty for a blank cell or a continuation cell.
    pub text: String,
    /// 1 for a normal cell, 2 for the first half of a wide character, 0 for its second half.
    pub width: u8,
    /// The style of the cell.
    pub style: Style,
}

impl Cell {
    fn blank(style: Style) -> Cell {
        Cell {
            text: String::new(),
            width: 1,
            style,
        }
    }

    fn continuation(style: Style) -> Cell {
        Cell {
            text: String::new(),
            width: 0,
            style,
        }
    }
}

/// The position and visibility of the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// Zero-based row.
    pub row: usize,
    /// Zero-based column.
    pub col: usize,
    /// False after `CSI ? 25 l`.
    pub visible: bool,
}

/// The terminal modes a program has switched on or off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modes {
    /// DECCKM (`?1`): cursor keys send application sequences.
    pub application_cursor_keys: bool,
    /// DECOM (`?6`): cursor addressing is relative to the scroll region.
    pub origin: bool,
    /// DECAWM (`?7`): text wraps at the right edge (on by default).
    pub autowrap: bool,
    /// IRM (`4`): printing inserts instead of overwriting.
    pub insert: bool,
    /// DECTCEM (`?25`): the cursor is visible (on by default).
    pub cursor_visible: bool,
    /// `?1000`: mouse button reporting.
    pub mouse_press: bool,
    /// `?1002`: mouse drag reporting.
    pub mouse_drag: bool,
    /// `?1003`: mouse motion reporting.
    pub mouse_motion: bool,
    /// `?1006`: SGR mouse encoding.
    pub mouse_sgr: bool,
    /// `?1004`: focus in and out reporting.
    pub focus_events: bool,
    /// `?2004`: bracketed paste.
    pub bracketed_paste: bool,
    /// `?2026`: synchronized output.
    pub synchronized_output: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Modes {
            application_cursor_keys: false,
            origin: false,
            autowrap: true,
            insert: false,
            cursor_visible: true,
            mouse_press: false,
            mouse_drag: false,
            mouse_motion: false,
            mouse_sgr: false,
            focus_events: false,
            bracketed_paste: false,
            synchronized_output: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    EscapeIntermediate,
    Csi,
    Osc,
    OscEscape,
    Ignore,
    IgnoreEscape,
}

#[derive(Debug, Clone, Copy)]
struct Saved {
    row: usize,
    col: usize,
    pending_wrap: bool,
    pen: Style,
    origin: bool,
    autowrap: bool,
}

type Grid = Vec<Vec<Cell>>;

fn blank_grid(rows: usize, cols: usize) -> Grid {
    vec![vec![Cell::blank(Style::default()); cols]; rows]
}

fn default_tab_stops(cols: usize) -> Vec<bool> {
    (0..cols).map(|col| col > 0 && col % 8 == 0).collect()
}

/// A model of a terminal display. See the module documentation for what it understands.
#[derive(Debug, Clone)]
pub struct Screen {
    rows: usize,
    cols: usize,
    buffers: [Grid; 2],
    active: usize,
    row: usize,
    col: usize,
    pending_wrap: bool,
    pen: Style,
    saved: Option<Saved>,
    scroll_top: usize,
    scroll_bottom: usize,
    modes: Modes,
    tab_stops: Vec<bool>,
    scrollback: VecDeque<String>,
    title: Option<String>,
    bells: usize,
    replies: Vec<u8>,
    default_fg: (u8, u8, u8),
    default_bg: (u8, u8, u8),
    last_cell: Option<(usize, usize)>,
    join_next: bool,
    state: State,
    csi_raw: Vec<u8>,
    csi_private: u8,
    csi_intermediates: Vec<u8>,
    csi_invalid: bool,
    escape_intermediates: Vec<u8>,
    osc: Vec<u8>,
    utf8: Vec<u8>,
    utf8_expected: usize,
}

impl Screen {
    /// A blank screen of `rows` by `cols` cells (each at least 1), cursor at the top left.
    pub fn new(rows: u16, cols: u16) -> Screen {
        let rows = usize::from(rows.max(1));
        let cols = usize::from(cols.max(1));
        Screen {
            rows,
            cols,
            buffers: [blank_grid(rows, cols), blank_grid(rows, cols)],
            active: 0,
            row: 0,
            col: 0,
            pending_wrap: false,
            pen: Style::default(),
            saved: None,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            modes: Modes::default(),
            tab_stops: default_tab_stops(cols),
            scrollback: VecDeque::new(),
            title: None,
            bells: 0,
            replies: Vec::new(),
            default_fg: (0xff, 0xff, 0xff),
            default_bg: (0, 0, 0),
            last_cell: None,
            join_next: false,
            state: State::Ground,
            csi_raw: Vec::new(),
            csi_private: 0,
            csi_intermediates: Vec::new(),
            csi_invalid: false,
            escape_intermediates: Vec::new(),
            osc: Vec::new(),
            utf8: Vec::new(),
            utf8_expected: 0,
        }
    }

    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Number of columns.
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// The cursor position and visibility.
    pub fn cursor(&self) -> Cursor {
        Cursor {
            row: self.row,
            col: self.col,
            visible: self.modes.cursor_visible,
        }
    }

    /// The modes the program has switched on or off.
    pub fn modes(&self) -> &Modes {
        &self.modes
    }

    /// True while the alternate screen is shown.
    pub fn is_alt_screen(&self) -> bool {
        self.active == 1
    }

    /// The window title set with OSC 0 or 2.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// How many times BEL arrived.
    pub fn bell_count(&self) -> usize {
        self.bells
    }

    /// The lines that scrolled off the top of the main screen, oldest first (trailing blanks
    /// trimmed). The alternate screen has no scrollback.
    pub fn scrollback(&self) -> &VecDeque<String> {
        &self.scrollback
    }

    /// The colours the terminal reports for OSC 10 (foreground) and OSC 11 (background) queries.
    pub fn set_default_colors(&mut self, fg: (u8, u8, u8), bg: (u8, u8, u8)) {
        self.default_fg = fg;
        self.default_bg = bg;
    }

    /// The bytes the terminal wants to send back to the program (answers to DSR, DA1 and colour
    /// queries) since the last call.
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies)
    }

    /// The cell at `row`, `col` (zero-based), if it is on the screen.
    pub fn cell(&self, row: usize, col: usize) -> Option<&Cell> {
        self.grid().get(row).and_then(|cells| cells.get(col))
    }

    /// The style of the cell at `row`, `col`.
    pub fn style_at(&self, row: usize, col: usize) -> Option<Style> {
        self.cell(row, col).map(|cell| cell.style)
    }

    /// The text of a row: the cells left to right, blank cells as spaces, trailing spaces
    /// removed. An out-of-range row is empty.
    pub fn row_text(&self, row: usize) -> String {
        let mut text = self.row_with_columns(row).0;
        text.truncate(text.trim_end_matches(' ').len());
        text
    }

    /// The text of a row without trimming, and for every cell that holds text the byte offset
    /// where the cell's text starts and the column of the cell.
    fn row_with_columns(&self, row: usize) -> (String, Vec<(usize, usize)>) {
        let mut text = String::new();
        let mut starts = Vec::new();
        let Some(cells) = self.grid().get(row) else {
            return (text, starts);
        };
        for (col, cell) in cells.iter().enumerate() {
            if cell.width == 0 {
                continue;
            }
            starts.push((text.len(), col));
            if cell.text.is_empty() {
                text.push(' ');
            } else {
                text.push_str(&cell.text);
            }
        }
        (text, starts)
    }

    /// All rows as text, joined with `\n` (no trailing newline), blank rows included.
    pub fn text(&self) -> String {
        (0..self.rows)
            .map(|row| self.row_text(row))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// True when some row of the screen contains `needle` (a needle never spans two rows).
    pub fn contains(&self, needle: &str) -> bool {
        self.find(needle).is_some()
    }

    /// The `(row, column)` of the first occurrence of `needle`, column counted in cells.
    pub fn find(&self, needle: &str) -> Option<(usize, usize)> {
        (0..self.rows).find_map(|row| {
            let (text, starts) = self.row_with_columns(row);
            let byte = text.trim_end_matches(' ').find(needle)?;
            let col = starts
                .iter()
                .rev()
                .find(|(start, _)| *start <= byte)
                .map_or(0, |(_, col)| *col);
            Some((row, col))
        })
    }

    /// The screen as golden text: the rows, with the blank rows at the bottom dropped.
    pub fn render(&self) -> String {
        let mut lines: Vec<String> = (0..self.rows).map(|row| self.row_text(row)).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// [`Screen::render`] followed, when any cell is styled, by a `--- styles` section with one
    /// line per run of equally styled cells: `row:first-last description` (zero-based, inclusive).
    pub fn render_styled(&self) -> String {
        let mut text = self.render();
        let mut runs = String::new();
        for (row, cells) in self.grid().iter().enumerate() {
            let mut col = 0;
            while col < cells.len() {
                let style = cells[col].style;
                let start = col;
                while col < cells.len() && cells[col].style == style {
                    col += 1;
                }
                if !style.is_default() {
                    let _ = writeln!(runs, "{row}:{start}-{} {}", col - 1, style.describe());
                }
            }
        }
        if !runs.is_empty() {
            text.push_str("\n--- styles\n");
            text.push_str(runs.trim_end_matches('\n'));
        }
        text
    }

    /// [`Screen::render_styled`] followed by a `--- cursor` line (position, visibility, and
    /// `alt` while the alternate screen is shown).
    pub fn render_full(&self) -> String {
        let mut text = self.render_styled();
        let _ = write!(
            text,
            "\n--- cursor {},{} {}{}",
            self.row,
            self.col,
            if self.modes.cursor_visible {
                "visible"
            } else {
                "hidden"
            },
            if self.is_alt_screen() { " alt" } else { "" }
        );
        text
    }

    /// Changes the size. The content stays where it is (cut off or padded with blanks, no
    /// reflow), the cursor is clamped, the scroll region is reset to the whole screen and the tab
    /// stops return to every eighth column.
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let rows = usize::from(rows.max(1));
        let cols = usize::from(cols.max(1));
        for grid in &mut self.buffers {
            grid.truncate(rows);
            while grid.len() < rows {
                grid.push(vec![Cell::blank(Style::default()); cols]);
            }
            for cells in grid.iter_mut() {
                cells.truncate(cols);
                if cells.last().is_some_and(|cell| cell.width == 2) {
                    let last = cells.len() - 1;
                    cells[last] = Cell::blank(Style::default());
                }
                while cells.len() < cols {
                    cells.push(Cell::blank(Style::default()));
                }
            }
        }
        self.rows = rows;
        self.cols = cols;
        self.row = self.row.min(rows - 1);
        self.col = self.col.min(cols - 1);
        self.pending_wrap = false;
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
        self.tab_stops = default_tab_stops(cols);
        self.last_cell = None;
    }

    /// Feeds bytes written by the program. They may be split anywhere, also inside an escape
    /// sequence or a UTF-8 character.
    pub fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.advance(byte);
        }
    }

    fn grid(&self) -> &Grid {
        &self.buffers[self.active]
    }

    fn grid_mut(&mut self) -> &mut Grid {
        &mut self.buffers[self.active]
    }

    fn erase_style(&self) -> Style {
        Style {
            bg: self.pen.bg,
            ..Style::default()
        }
    }

    // ---- the parser ----

    fn advance(&mut self, byte: u8) {
        match self.state {
            State::Ground => self.ground(byte),
            State::Escape => self.escape(byte),
            State::EscapeIntermediate => self.escape_intermediate(byte),
            State::Csi => self.csi_byte(byte),
            State::Osc => self.osc_byte(byte),
            State::OscEscape => {
                if byte == b'\\' {
                    self.osc_dispatch(false);
                    self.state = State::Ground;
                } else {
                    self.state = State::Escape;
                    self.escape(byte);
                }
            }
            State::Ignore => match byte {
                0x1B => self.state = State::IgnoreEscape,
                0x18 | 0x1A => self.state = State::Ground,
                _ => {}
            },
            State::IgnoreEscape => {
                if byte == b'\\' {
                    self.state = State::Ground;
                } else {
                    self.state = State::Escape;
                    self.escape(byte);
                }
            }
        }
    }

    fn ground(&mut self, byte: u8) {
        if !self.utf8.is_empty() {
            if (0x80..0xC0).contains(&byte) {
                self.utf8.push(byte);
                if self.utf8.len() == self.utf8_expected {
                    let decoded = std::str::from_utf8(&self.utf8)
                        .ok()
                        .and_then(|s| s.chars().next());
                    self.utf8.clear();
                    self.print(decoded.unwrap_or('\u{FFFD}'));
                }
                return;
            }
            self.utf8.clear();
            self.print('\u{FFFD}');
        }
        match byte {
            0x1B => {
                self.state = State::Escape;
                self.escape_intermediates.clear();
            }
            0x00..=0x1A | 0x1C..=0x1F => self.control(byte),
            0x20..=0x7E => self.print(char::from(byte)),
            0x7F => {}
            0xC2..=0xDF => self.start_utf8(byte, 2),
            0xE0..=0xEF => self.start_utf8(byte, 3),
            0xF0..=0xF4 => self.start_utf8(byte, 4),
            _ => self.print('\u{FFFD}'),
        }
    }

    fn start_utf8(&mut self, lead: u8, expected: usize) {
        self.utf8.push(lead);
        self.utf8_expected = expected;
    }

    fn escape(&mut self, byte: u8) {
        match byte {
            b'[' => {
                self.csi_raw.clear();
                self.csi_private = 0;
                self.csi_intermediates.clear();
                self.csi_invalid = false;
                self.state = State::Csi;
            }
            b']' => {
                self.osc.clear();
                self.state = State::Osc;
            }
            b'P' | b'X' | b'^' | b'_' => self.state = State::Ignore,
            0x20..=0x2F => {
                self.escape_intermediates.push(byte);
                self.state = State::EscapeIntermediate;
            }
            0x1B => {}
            0x18 | 0x1A => self.state = State::Ground,
            0x00..=0x1F => self.control(byte),
            0x30..=0x7E => {
                self.esc_dispatch(byte);
                self.state = State::Ground;
            }
            _ => self.state = State::Ground,
        }
    }

    fn escape_intermediate(&mut self, byte: u8) {
        match byte {
            0x20..=0x2F => self.escape_intermediates.push(byte),
            0x30..=0x7E => {
                self.esc_dispatch(byte);
                self.state = State::Ground;
            }
            0x1B => {
                self.escape_intermediates.clear();
                self.state = State::Escape;
            }
            0x00..=0x1F => {
                if byte == 0x18 || byte == 0x1A {
                    self.state = State::Ground;
                } else {
                    self.control(byte);
                }
            }
            _ => self.state = State::Ground,
        }
    }

    fn csi_byte(&mut self, byte: u8) {
        match byte {
            0x1B => {
                self.escape_intermediates.clear();
                self.state = State::Escape;
            }
            0x18 | 0x1A => self.state = State::Ground,
            0x00..=0x1F => self.control(byte),
            0x20..=0x2F => self.csi_intermediates.push(byte),
            0x30..=0x3B => {
                if !self.csi_intermediates.is_empty() {
                    self.csi_invalid = true;
                } else if self.csi_raw.len() < MAX_CSI_BYTES {
                    self.csi_raw.push(byte);
                }
            }
            0x3C..=0x3F => {
                if self.csi_raw.is_empty()
                    && self.csi_private == 0
                    && self.csi_intermediates.is_empty()
                {
                    self.csi_private = byte;
                } else {
                    self.csi_invalid = true;
                }
            }
            0x40..=0x7E => {
                self.csi_dispatch(byte);
                self.state = State::Ground;
            }
            _ => self.state = State::Ground,
        }
    }

    fn osc_byte(&mut self, byte: u8) {
        match byte {
            0x07 => {
                self.osc_dispatch(true);
                self.state = State::Ground;
            }
            0x1B => self.state = State::OscEscape,
            0x18 | 0x1A => self.state = State::Ground,
            _ => {
                if self.osc.len() < MAX_OSC_BYTES {
                    self.osc.push(byte);
                }
            }
        }
    }

    fn control(&mut self, byte: u8) {
        self.last_cell = None;
        self.join_next = false;
        match byte {
            0x07 => self.bells += 1,
            0x08 => {
                self.col = self.col.saturating_sub(1);
                self.pending_wrap = false;
            }
            0x09 => self.tab_forward(1),
            0x0A..=0x0C => self.index(),
            0x0D => {
                self.col = 0;
                self.pending_wrap = false;
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, byte: u8) {
        self.last_cell = None;
        self.join_next = false;
        let intermediates = std::mem::take(&mut self.escape_intermediates);
        if intermediates.as_slice() == b"#" {
            if byte == b'8' {
                let style = Style::default();
                for cells in self.grid_mut().iter_mut() {
                    for cell in cells.iter_mut() {
                        *cell = Cell {
                            text: "E".to_owned(),
                            width: 1,
                            style,
                        };
                    }
                }
            }
            return;
        }
        if !intermediates.is_empty() {
            return;
        }
        match byte {
            b'7' => self.save_cursor(),
            b'8' => self.restore_cursor(),
            b'D' => self.index(),
            b'E' => {
                self.col = 0;
                self.index();
            }
            b'M' => self.reverse_index(),
            b'H' => {
                if let Some(stop) = self.tab_stops.get_mut(self.col) {
                    *stop = true;
                }
            }
            b'c' => self.reset(),
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, final_byte: u8) {
        self.last_cell = None;
        self.join_next = false;
        if self.csi_invalid {
            return;
        }
        let params = parse_params(&self.csi_raw);
        if !self.csi_intermediates.is_empty() {
            if self.csi_intermediates.as_slice() == b"!" && final_byte == b'p' {
                self.soft_reset();
            }
            return;
        }
        let private = self.csi_private;
        let n = count(&params, 0);
        match (private, final_byte) {
            (0, b'A') => self.cursor_up(n),
            (0, b'B' | b'e') => self.cursor_down(n),
            (0, b'C' | b'a') => self.move_to_col(self.col.saturating_add(n)),
            (0, b'D') => self.move_to_col(self.col.saturating_sub(n)),
            (0, b'E') => {
                self.cursor_down(n);
                self.move_to_col(0);
            }
            (0, b'F') => {
                self.cursor_up(n);
                self.move_to_col(0);
            }
            (0, b'G' | b'`') => self.move_to_col(n - 1),
            (0, b'd') => self.move_to_row(n - 1),
            (0, b'H' | b'f') => self.cursor_position(n, count(&params, 1)),
            (0, b'I') => self.tab_forward(n),
            (0, b'Z') => self.tab_backward(n),
            (0, b'J') => self.erase_display(arg(&params, 0).unwrap_or(0)),
            (0, b'K') => self.erase_line(arg(&params, 0).unwrap_or(0)),
            (0, b'L') => self.insert_lines(n),
            (0, b'M') => self.delete_lines(n),
            (0, b'P') => self.delete_chars(n),
            (0, b'@') => self.insert_chars(n),
            (0, b'X') => self.erase_chars(n),
            (0, b'S') => self.scroll_up(n),
            (0, b'T') => {
                if params.len() <= 1 {
                    self.scroll_down(n);
                }
            }
            (0, b'g') => match arg(&params, 0).unwrap_or(0) {
                0 => {
                    if let Some(stop) = self.tab_stops.get_mut(self.col) {
                        *stop = false;
                    }
                }
                3 => self.tab_stops.iter_mut().for_each(|stop| *stop = false),
                _ => {}
            },
            (0, b'r') => self.set_scroll_region(&params),
            (0, b's') => {
                if params.is_empty() {
                    self.save_cursor();
                }
            }
            (0, b'u') => self.restore_cursor(),
            (0, b'm') => self.sgr(&params),
            (0, b'h') => self.ansi_modes(&params, true),
            (0, b'l') => self.ansi_modes(&params, false),
            (b'?', b'h') => self.private_modes(&params, true),
            (b'?', b'l') => self.private_modes(&params, false),
            (0, b'n') => self.device_status(arg(&params, 0).unwrap_or(0), false),
            (b'?', b'n') => self.device_status(arg(&params, 0).unwrap_or(0), true),
            (0, b'c') if arg(&params, 0).unwrap_or(0) == 0 => {
                self.replies.extend_from_slice(b"\x1b[?62;22c");
            }
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, bel_terminated: bool) {
        self.last_cell = None;
        self.join_next = false;
        let text = String::from_utf8_lossy(&self.osc).into_owned();
        let (code, value) = text.split_once(';').unwrap_or((text.as_str(), ""));
        match code {
            "0" | "2" => self.title = Some(value.to_owned()),
            "10" | "11" if value == "?" => {
                let (r, g, b) = if code == "10" {
                    self.default_fg
                } else {
                    self.default_bg
                };
                let terminator = if bel_terminated { "\x07" } else { "\x1b\\" };
                let reply = format!(
                    "\x1b]{code};rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}{terminator}"
                );
                self.replies.extend_from_slice(reply.as_bytes());
            }
            _ => {}
        }
    }

    // ---- printing ----

    fn print(&mut self, c: char) {
        let mut width = char_width(c);
        if width == 0 || (is_emoji_modifier(c) && self.after_emoji()) {
            self.attach_zero_width(c);
            return;
        }
        if self.join_next {
            self.join_next = false;
            if let Some((row, col)) = self.last_cell {
                self.grid_mut()[row][col].text.push(c);
                return;
            }
        }
        if is_regional_indicator(c) && self.pair_regional_indicator(c) {
            return;
        }
        if self.pending_wrap {
            self.wrap_line();
        }
        if width == 2 && self.cols < 2 {
            width = 1;
        }
        if width == 2 && self.col + 1 >= self.cols {
            if !self.modes.autowrap {
                return;
            }
            let (row, col) = (self.row, self.col);
            self.clear_cell(row, col, Style::default());
            self.wrap_line();
        }
        let (row, col) = (self.row, self.col);
        if self.modes.insert {
            self.shift_right(row, col, width);
        }
        let pen = self.pen;
        self.clear_cell(row, col, Style::default());
        if width == 2 {
            self.clear_cell(row, col + 1, Style::default());
        }
        let grid = self.grid_mut();
        grid[row][col] = Cell {
            text: c.to_string(),
            width: width as u8,
            style: pen,
        };
        if width == 2 {
            grid[row][col + 1] = Cell::continuation(pen);
        }
        self.last_cell = Some((row, col));
        let next = col + width;
        if next >= self.cols {
            self.col = self.cols - 1;
            self.pending_wrap = self.modes.autowrap;
        } else {
            self.col = next;
        }
    }

    fn wrap_line(&mut self) {
        self.col = 0;
        self.pending_wrap = false;
        self.index();
    }

    /// The text of the last printed cell ends in an emoji (a modifier may attach to it).
    fn after_emoji(&self) -> bool {
        self.last_cell.is_some_and(|(row, col)| {
            self.grid()[row][col]
                .text
                .chars()
                .last()
                .is_some_and(|c| u32::from(c) >= 0x1F000)
        })
    }

    fn attach_zero_width(&mut self, c: char) {
        let Some((row, col)) = self.last_cell else {
            return;
        };
        let cols = self.cols;
        let cell = &mut self.grid_mut()[row][col];
        cell.text.push(c);
        let first = cell.text.chars().next().map_or(0, u32::from);
        let widen = c == '\u{FE0F}'
            && cell.width == 1
            && (first == 0xA9 || first == 0xAE || first >= 0x203C);
        if c == '\u{200D}' {
            self.join_next = true;
        }
        if widen && col + 1 < cols {
            self.widen_last(row, col);
        }
    }

    fn pair_regional_indicator(&mut self, c: char) -> bool {
        let Some((row, col)) = self.last_cell else {
            return false;
        };
        let cell = &self.grid()[row][col];
        let single = cell.width == 1 && cell.text.chars().count() == 1;
        if !single || !cell.text.chars().all(is_regional_indicator) {
            return false;
        }
        self.grid_mut()[row][col].text.push(c);
        if col + 1 < self.cols {
            self.widen_last(row, col);
        }
        true
    }

    /// Makes the one-cell grapheme at `row`, `col` two cells wide (there is room), moving the
    /// cursor over the new second cell when it stood right behind the grapheme.
    fn widen_last(&mut self, row: usize, col: usize) {
        let style = self.grid()[row][col].style;
        self.clear_cell(row, col + 1, Style::default());
        let grid = self.grid_mut();
        grid[row][col].width = 2;
        grid[row][col + 1] = Cell::continuation(style);
        if self.row == row && self.col == col + 1 && !self.pending_wrap {
            if col + 2 >= self.cols {
                self.col = self.cols - 1;
                self.pending_wrap = self.modes.autowrap;
            } else {
                self.col = col + 2;
            }
        }
    }

    /// Blanks the cell at `row`, `col` with `style`, and the other half of a wide character that
    /// the cell belongs to.
    fn clear_cell(&mut self, row: usize, col: usize, style: Style) {
        let cols = self.cols;
        let cells = &mut self.grid_mut()[row];
        match cells[col].width {
            2 if col + 1 < cols => cells[col + 1] = Cell::blank(style),
            0 if col > 0 => cells[col - 1] = Cell::blank(style),
            _ => {}
        }
        cells[col] = Cell::blank(style);
    }

    fn shift_right(&mut self, row: usize, col: usize, by: usize) {
        let cols = self.cols;
        let cells = &mut self.grid_mut()[row];
        for target in (col + by..cols).rev() {
            cells[target] = cells[target - by].clone();
        }
        if cells.last().is_some_and(|cell| cell.width == 2) {
            cells[cols - 1] = Cell::blank(Style::default());
        }
    }

    // ---- cursor movement ----

    fn region_bounds(&self) -> (usize, usize) {
        if self.modes.origin {
            (self.scroll_top, self.scroll_bottom)
        } else {
            (0, self.rows - 1)
        }
    }

    fn cursor_up(&mut self, n: usize) {
        let floor = if self.row >= self.scroll_top {
            self.scroll_top
        } else {
            0
        };
        self.row = self.row.saturating_sub(n).max(floor);
        self.pending_wrap = false;
    }

    fn cursor_down(&mut self, n: usize) {
        let ceiling = if self.row <= self.scroll_bottom {
            self.scroll_bottom
        } else {
            self.rows - 1
        };
        self.row = self.row.saturating_add(n).min(ceiling);
        self.pending_wrap = false;
    }

    fn move_to_col(&mut self, col: usize) {
        self.col = col.min(self.cols - 1);
        self.pending_wrap = false;
    }

    fn move_to_row(&mut self, row: usize) {
        let (top, bottom) = self.region_bounds();
        self.row = top.saturating_add(row).min(bottom);
        self.pending_wrap = false;
    }

    fn cursor_position(&mut self, row: usize, col: usize) {
        self.move_to_row(row - 1);
        self.move_to_col(col - 1);
    }

    fn tab_forward(&mut self, times: usize) {
        for _ in 0..times {
            let next = (self.col + 1..self.cols)
                .find(|&c| self.tab_stops[c])
                .unwrap_or(self.cols - 1);
            self.col = next;
        }
        self.pending_wrap = false;
    }

    fn tab_backward(&mut self, times: usize) {
        for _ in 0..times {
            let previous = (0..self.col)
                .rev()
                .find(|&c| self.tab_stops[c])
                .unwrap_or(0);
            self.col = previous;
        }
        self.pending_wrap = false;
    }

    /// IND and LF: down one line, scrolling at the bottom of the scroll region.
    fn index(&mut self) {
        self.pending_wrap = false;
        if self.row == self.scroll_bottom {
            self.scroll_region_up(self.scroll_top, self.scroll_bottom, 1, true);
        } else if self.row + 1 < self.rows {
            self.row += 1;
        }
    }

    /// RI: up one line, scrolling down at the top of the scroll region.
    fn reverse_index(&mut self) {
        self.pending_wrap = false;
        if self.row == self.scroll_top {
            self.scroll_region_down(self.scroll_top, self.scroll_bottom, 1);
        } else if self.row > 0 {
            self.row -= 1;
        }
    }

    fn save_cursor(&mut self) {
        self.saved = Some(Saved {
            row: self.row,
            col: self.col,
            pending_wrap: self.pending_wrap,
            pen: self.pen,
            origin: self.modes.origin,
            autowrap: self.modes.autowrap,
        });
    }

    fn restore_cursor(&mut self) {
        match self.saved {
            Some(saved) => {
                self.row = saved.row.min(self.rows - 1);
                self.col = saved.col.min(self.cols - 1);
                self.pending_wrap = saved.pending_wrap;
                self.pen = saved.pen;
                self.modes.origin = saved.origin;
                self.modes.autowrap = saved.autowrap;
            }
            None => {
                self.row = 0;
                self.col = 0;
                self.pending_wrap = false;
                self.pen = Style::default();
                self.modes.origin = false;
            }
        }
    }

    fn home(&mut self) {
        self.row = if self.modes.origin {
            self.scroll_top
        } else {
            0
        };
        self.col = 0;
        self.pending_wrap = false;
    }

    // ---- scrolling and erasing ----

    fn scroll_region_up(&mut self, top: usize, bottom: usize, n: usize, keep: bool) {
        let n = n.min(bottom - top + 1);
        if n == 0 {
            return;
        }
        if keep && self.active == 0 && top == 0 {
            for row in 0..n {
                let line = self.row_text(row);
                self.scrollback.push_back(line);
                if self.scrollback.len() > MAX_SCROLLBACK {
                    self.scrollback.pop_front();
                }
            }
        }
        let style = self.erase_style();
        let cols = self.cols;
        let grid = self.grid_mut();
        grid[top..=bottom].rotate_left(n);
        for cells in &mut grid[bottom + 1 - n..=bottom] {
            *cells = vec![Cell::blank(style); cols];
        }
    }

    fn scroll_region_down(&mut self, top: usize, bottom: usize, n: usize) {
        let n = n.min(bottom - top + 1);
        if n == 0 {
            return;
        }
        let style = self.erase_style();
        let cols = self.cols;
        let grid = self.grid_mut();
        grid[top..=bottom].rotate_right(n);
        for cells in &mut grid[top..top + n] {
            *cells = vec![Cell::blank(style); cols];
        }
    }

    fn scroll_up(&mut self, n: usize) {
        self.scroll_region_up(self.scroll_top, self.scroll_bottom, n, true);
    }

    fn scroll_down(&mut self, n: usize) {
        self.scroll_region_down(self.scroll_top, self.scroll_bottom, n);
    }

    fn insert_lines(&mut self, n: usize) {
        if self.row >= self.scroll_top && self.row <= self.scroll_bottom {
            self.scroll_region_down(self.row, self.scroll_bottom, n);
            self.col = 0;
            self.pending_wrap = false;
        }
    }

    fn delete_lines(&mut self, n: usize) {
        if self.row >= self.scroll_top && self.row <= self.scroll_bottom {
            self.scroll_region_up(self.row, self.scroll_bottom, n, false);
            self.col = 0;
            self.pending_wrap = false;
        }
    }

    fn erase_cells(&mut self, row: usize, from: usize, to: usize) {
        let style = self.erase_style();
        for col in from..to.min(self.cols) {
            self.clear_cell(row, col, style);
        }
    }

    fn erase_line(&mut self, mode: u32) {
        let (row, col, cols) = (self.row, self.col, self.cols);
        match mode {
            0 => self.erase_cells(row, col, cols),
            1 => self.erase_cells(row, 0, col + 1),
            2 => self.erase_cells(row, 0, cols),
            _ => {}
        }
        self.pending_wrap = false;
    }

    fn erase_display(&mut self, mode: u32) {
        let (row, col, cols) = (self.row, self.col, self.cols);
        match mode {
            0 => {
                self.erase_cells(row, col, cols);
                for below in row + 1..self.rows {
                    self.erase_cells(below, 0, cols);
                }
            }
            1 => {
                for above in 0..row {
                    self.erase_cells(above, 0, cols);
                }
                self.erase_cells(row, 0, col + 1);
            }
            2 => {
                for every in 0..self.rows {
                    self.erase_cells(every, 0, cols);
                }
            }
            3 => self.scrollback.clear(),
            _ => {}
        }
        self.pending_wrap = false;
    }

    fn erase_chars(&mut self, n: usize) {
        let (row, col) = (self.row, self.col);
        self.erase_cells(row, col, col.saturating_add(n));
        self.pending_wrap = false;
    }

    fn insert_chars(&mut self, n: usize) {
        let (row, col, cols) = (self.row, self.col, self.cols);
        let style = self.erase_style();
        let n = n.min(cols - col);
        let cells = &mut self.grid_mut()[row];
        if cells[col].width == 0 && col > 0 {
            // The insertion point is inside a wide character: it is destroyed.
            cells[col - 1] = Cell::blank(style);
            cells[col] = Cell::blank(style);
        }
        cells[col..].rotate_right(n);
        for cell in &mut cells[col..col + n] {
            *cell = Cell::blank(style);
        }
        if cells[cols - 1].width == 2 {
            cells[cols - 1] = Cell::blank(style);
        }
        self.pending_wrap = false;
    }

    fn delete_chars(&mut self, n: usize) {
        let (row, col, cols) = (self.row, self.col, self.cols);
        let style = self.erase_style();
        self.clear_cell(row, col, style);
        let n = n.min(cols - col);
        let cells = &mut self.grid_mut()[row];
        cells[col..].rotate_left(n);
        for cell in &mut cells[cols - n..] {
            *cell = Cell::blank(style);
        }
        if cells[col].width == 0 {
            cells[col] = Cell::blank(style);
        }
        self.pending_wrap = false;
    }

    fn set_scroll_region(&mut self, params: &[Vec<Option<u32>>]) {
        let top = count(params, 0);
        let bottom = arg(params, 1)
            .filter(|value| *value > 0)
            .map_or(self.rows, |v| v as usize);
        if top < bottom && bottom <= self.rows {
            self.scroll_top = top - 1;
            self.scroll_bottom = bottom - 1;
        } else if params.is_empty() {
            self.scroll_top = 0;
            self.scroll_bottom = self.rows - 1;
        } else {
            return;
        }
        self.home();
    }

    // ---- modes, SGR, queries ----

    fn ansi_modes(&mut self, params: &[Vec<Option<u32>>], on: bool) {
        for param in params {
            if param.first() == Some(&Some(4)) {
                self.modes.insert = on;
            }
        }
    }

    fn private_modes(&mut self, params: &[Vec<Option<u32>>], on: bool) {
        for mode in params
            .iter()
            .filter_map(|param| param.first().copied().flatten())
        {
            match mode {
                1 => self.modes.application_cursor_keys = on,
                6 => {
                    self.modes.origin = on;
                    self.home();
                }
                7 => {
                    self.modes.autowrap = on;
                    if !on {
                        self.pending_wrap = false;
                    }
                }
                25 => self.modes.cursor_visible = on,
                47 => self.switch_screen(on, false, false),
                1047 => self.switch_screen(on, false, !on),
                1048 => {
                    if on {
                        self.save_cursor();
                    } else {
                        self.restore_cursor();
                    }
                }
                1049 => self.switch_screen(on, true, on),
                1000 => self.modes.mouse_press = on,
                1002 => self.modes.mouse_drag = on,
                1003 => self.modes.mouse_motion = on,
                1004 => self.modes.focus_events = on,
                1006 => self.modes.mouse_sgr = on,
                2004 => self.modes.bracketed_paste = on,
                2026 => self.modes.synchronized_output = on,
                _ => {}
            }
        }
    }

    /// Shows the alternate (`alt`) or the main screen. With `save` the cursor is saved on the way
    /// in and restored on the way out; with `clear` the alternate screen is blanked first.
    fn switch_screen(&mut self, alt: bool, save: bool, clear: bool) {
        if alt == self.is_alt_screen() {
            return;
        }
        if alt && save {
            self.save_cursor();
        }
        if clear && !alt {
            self.buffers[1] = blank_grid(self.rows, self.cols);
        }
        self.active = usize::from(alt);
        if clear && alt {
            self.buffers[1] = blank_grid(self.rows, self.cols);
        }
        if !alt && save {
            self.restore_cursor();
        }
        self.pending_wrap = false;
    }

    fn device_status(&mut self, request: u32, private: bool) {
        match request {
            5 if !private => self.replies.extend_from_slice(b"\x1b[0n"),
            6 => {
                let (top, _) = self.region_bounds();
                let row = self.row - top.min(self.row) + 1;
                let marker = if private { "?" } else { "" };
                let reply = format!("\x1b[{marker}{row};{}R", self.col + 1);
                self.replies.extend_from_slice(reply.as_bytes());
            }
            _ => {}
        }
    }

    fn sgr(&mut self, params: &[Vec<Option<u32>>]) {
        if params.is_empty() {
            self.pen = Style::default();
            return;
        }
        let mut index = 0;
        while index < params.len() {
            let param = &params[index];
            let code = param.first().copied().flatten().unwrap_or(0);
            match code {
                0 => self.pen = Style::default(),
                1 => self.pen.attrs.insert(Attrs::BOLD),
                2 => self.pen.attrs.insert(Attrs::DIM),
                3 => self.pen.attrs.insert(Attrs::ITALIC),
                4 => {
                    if param.get(1) == Some(&Some(0)) {
                        self.pen.attrs.remove(Attrs::UNDERLINE);
                    } else {
                        self.pen.attrs.insert(Attrs::UNDERLINE);
                    }
                }
                5 | 6 => self.pen.attrs.insert(Attrs::BLINK),
                7 => self.pen.attrs.insert(Attrs::REVERSE),
                8 => self.pen.attrs.insert(Attrs::HIDDEN),
                9 => self.pen.attrs.insert(Attrs::STRIKE),
                21 => self.pen.attrs.insert(Attrs::UNDERLINE),
                22 => self.pen.attrs.remove(Attrs::BOLD | Attrs::DIM),
                23 => self.pen.attrs.remove(Attrs::ITALIC),
                24 => self.pen.attrs.remove(Attrs::UNDERLINE),
                25 => self.pen.attrs.remove(Attrs::BLINK),
                27 => self.pen.attrs.remove(Attrs::REVERSE),
                28 => self.pen.attrs.remove(Attrs::HIDDEN),
                29 => self.pen.attrs.remove(Attrs::STRIKE),
                30..=37 => self.pen.fg = Color::Indexed((code - 30) as u8),
                39 => self.pen.fg = Color::Default,
                40..=47 => self.pen.bg = Color::Indexed((code - 40) as u8),
                49 => self.pen.bg = Color::Default,
                90..=97 => self.pen.fg = Color::Indexed((code - 90 + 8) as u8),
                100..=107 => self.pen.bg = Color::Indexed((code - 100 + 8) as u8),
                38 | 48 | 58 => {
                    let (color, used) = extended_color(params, index);
                    if let Some(color) = color {
                        match code {
                            38 => self.pen.fg = color,
                            48 => self.pen.bg = color,
                            _ => {}
                        }
                    }
                    index += used;
                }
                _ => {}
            }
            index += 1;
        }
    }

    fn soft_reset(&mut self) {
        self.pen = Style::default();
        self.modes = Modes::default();
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
        self.saved = None;
        self.pending_wrap = false;
    }

    /// RIS: everything but the size returns to the initial state.
    fn reset(&mut self) {
        let (rows, cols) = (self.rows, self.cols);
        let (fg, bg) = (self.default_fg, self.default_bg);
        let replies = std::mem::take(&mut self.replies);
        *self = Screen::new(rows as u16, cols as u16);
        self.default_fg = fg;
        self.default_bg = bg;
        self.replies = replies;
    }
}

/// The first value of parameter `index` (`None` when it is absent or empty).
fn arg(params: &[Vec<Option<u32>>], index: usize) -> Option<u32> {
    params
        .get(index)
        .and_then(|param| param.first().copied().flatten())
}

/// The count at parameter `index`: absent, empty and 0 all mean 1.
fn count(params: &[Vec<Option<u32>>], index: usize) -> usize {
    arg(params, index)
        .filter(|value| *value > 0)
        .map_or(1, |value| value as usize)
}

/// Splits the parameter bytes of a CSI sequence at `;` and then at `:`.
fn parse_params(raw: &[u8]) -> Vec<Vec<Option<u32>>> {
    if raw.is_empty() {
        return Vec::new();
    }
    raw.split(|byte| *byte == b';')
        .map(|param| {
            param
                .split(|byte| *byte == b':')
                .map(|digits| {
                    if digits.is_empty() {
                        None
                    } else {
                        let value = digits.iter().fold(0_u32, |acc, digit| {
                            (acc * 10 + u32::from(digit - b'0')).min(MAX_PARAM)
                        });
                        Some(value)
                    }
                })
                .collect()
        })
        .collect()
}

/// Reads the colour that follows SGR 38, 48 or 58 at `params[index]`, in the `38;5;n`,
/// `38;2;r;g;b`, `38:5:n` and `38:2:[cs]:r:g:b` forms. Returns the colour (if the sequence was
/// complete) and how many further parameters were used up.
fn extended_color(params: &[Vec<Option<u32>>], index: usize) -> (Option<Color>, usize) {
    let byte = |value: Option<u32>| value.unwrap_or(0).min(255) as u8;
    let head = &params[index];
    if head.len() > 1 {
        return match head[1] {
            Some(5) => (head.get(2).map(|value| Color::Indexed(byte(*value))), 0),
            Some(2) if head.len() >= 5 => {
                let rgb = &head[head.len() - 3..];
                (
                    Some(Color::Rgb(byte(rgb[0]), byte(rgb[1]), byte(rgb[2]))),
                    0,
                )
            }
            _ => (None, 0),
        };
    }
    match arg(params, index + 1) {
        Some(5) => match params.get(index + 2) {
            Some(value) => (
                Some(Color::Indexed(byte(value.first().copied().flatten()))),
                2,
            ),
            None => (None, 1),
        },
        Some(2) => {
            if params.len() >= index + 5 {
                let channel = |offset: usize| byte(arg(params, index + offset));
                (Some(Color::Rgb(channel(2), channel(3), channel(4))), 4)
            } else {
                (None, params.len() - index - 1)
            }
        }
        _ => (None, 0),
    }
}

const WIDE: &[(u32, u32)] = &[
    (0x1100, 0x115F),
    (0x231A, 0x231B),
    (0x2329, 0x232A),
    (0x23E9, 0x23EC),
    (0x23F0, 0x23F0),
    (0x23F3, 0x23F3),
    (0x25FD, 0x25FE),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267F, 0x267F),
    (0x2693, 0x2693),
    (0x26A1, 0x26A1),
    (0x26AA, 0x26AB),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26CE, 0x26CE),
    (0x26D4, 0x26D4),
    (0x26EA, 0x26EA),
    (0x26F2, 0x26F3),
    (0x26F5, 0x26F5),
    (0x26FA, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2705, 0x2705),
    (0x270A, 0x270B),
    (0x2728, 0x2728),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x2E80, 0x303E),
    (0x3041, 0x33FF),
    (0x3400, 0x4DBF),
    (0x4E00, 0xA4CF),
    (0xA960, 0xA97F),
    (0xAC00, 0xD7A3),
    (0xF900, 0xFAFF),
    (0xFE10, 0xFE19),
    (0xFE30, 0xFE6F),
    (0xFF00, 0xFF60),
    (0xFFE0, 0xFFE6),
    (0x16FE0, 0x16FE4),
    (0x17000, 0x18CFF),
    (0x1B000, 0x1B2FF),
    (0x1F004, 0x1F004),
    (0x1F0CF, 0x1F0CF),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F200, 0x1F202),
    (0x1F210, 0x1F23B),
    (0x1F240, 0x1F248),
    (0x1F250, 0x1F251),
    (0x1F260, 0x1F265),
    (0x1F300, 0x1F320),
    (0x1F32D, 0x1F335),
    (0x1F337, 0x1F37C),
    (0x1F37E, 0x1F393),
    (0x1F3A0, 0x1F3CA),
    (0x1F3CF, 0x1F3D3),
    (0x1F3E0, 0x1F3F0),
    (0x1F3F4, 0x1F3F4),
    (0x1F3F8, 0x1F43E),
    (0x1F440, 0x1F440),
    (0x1F442, 0x1F4FC),
    (0x1F4FF, 0x1F53D),
    (0x1F54B, 0x1F54E),
    (0x1F550, 0x1F567),
    (0x1F57A, 0x1F57A),
    (0x1F595, 0x1F596),
    (0x1F5A4, 0x1F5A4),
    (0x1F5FB, 0x1F64F),
    (0x1F680, 0x1F6C5),
    (0x1F6CC, 0x1F6CC),
    (0x1F6D0, 0x1F6D2),
    (0x1F6D5, 0x1F6D7),
    (0x1F6DC, 0x1F6DF),
    (0x1F6EB, 0x1F6EC),
    (0x1F6F4, 0x1F6FC),
    (0x1F7E0, 0x1F7EB),
    (0x1F7F0, 0x1F7F0),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1F9FF),
    (0x1FA70, 0x1FAFF),
    (0x20000, 0x2FFFD),
    (0x30000, 0x3FFFD),
];

const ZERO: &[(u32, u32)] = &[
    (0x0300, 0x036F),
    (0x0483, 0x0489),
    (0x0591, 0x05BD),
    (0x05BF, 0x05BF),
    (0x05C1, 0x05C2),
    (0x05C4, 0x05C5),
    (0x05C7, 0x05C7),
    (0x0610, 0x061A),
    (0x064B, 0x065F),
    (0x0670, 0x0670),
    (0x06D6, 0x06DC),
    (0x06DF, 0x06E4),
    (0x06E7, 0x06E8),
    (0x06EA, 0x06ED),
    (0x0900, 0x0902),
    (0x093A, 0x093A),
    (0x093C, 0x093C),
    (0x0941, 0x0948),
    (0x094D, 0x094D),
    (0x0951, 0x0957),
    (0x0962, 0x0963),
    (0x0E31, 0x0E31),
    (0x0E34, 0x0E3A),
    (0x0E47, 0x0E4E),
    (0x1160, 0x11FF),
    (0x1AB0, 0x1AFF),
    (0x1DC0, 0x1DFF),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x20D0, 0x20FF),
    (0xFE00, 0xFE0F),
    (0xFE20, 0xFE2F),
    (0xFEFF, 0xFEFF),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
];

fn in_table(table: &[(u32, u32)], code: u32) -> bool {
    table
        .binary_search_by(|&(low, high)| {
            if code < low {
                std::cmp::Ordering::Greater
            } else if code > high {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

fn is_emoji_modifier(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

/// The number of cells `c` occupies: 0 for control, combining and zero-width characters, 2 for
/// wide and fullwidth characters (CJK, Hangul, fullwidth forms, emoji presentation), else 1.
///
/// The tables are an approximation of Unicode East Asian Width W and F plus the common combining
/// and format blocks, not the full data: the terminal library under test has the authoritative
/// width table, and a mismatch for a rare character shows up as a misaligned golden file, not as
/// a hidden error.
pub fn char_width(c: char) -> usize {
    let code = u32::from(c);
    if code < 0x20 || (0x7F..0xA0).contains(&code) {
        return 0;
    }
    if code < 0x300 {
        return 1;
    }
    if in_table(ZERO, code) {
        return 0;
    }
    if in_table(WIDE, code) { 2 } else { 1 }
}

/// What can go wrong while driving a program.
#[derive(Debug)]
pub enum DriverError {
    /// An operating-system or runtime error.
    Rt(RtError),
    /// The cancel token fired.
    Cancelled(CancelReason),
    /// The condition was not met in time; `screen` is the screen at that moment.
    Timeout {
        /// How long the driver waited.
        waited: Duration,
        /// [`Screen::render`] of the final screen.
        screen: String,
    },
    /// The program closed its terminal (it exited) before the condition was met.
    Eof {
        /// [`Screen::render`] of the final screen.
        screen: String,
    },
}

impl fmt::Display for DriverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DriverError::Rt(error) => write!(f, "{error}"),
            DriverError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            DriverError::Timeout { waited, screen } => {
                write!(f, "timed out after {waited:?}; the screen was:\n{screen}")
            }
            DriverError::Eof { screen } => {
                write!(
                    f,
                    "the program closed its terminal first; the screen was:\n{screen}"
                )
            }
        }
    }
}

impl std::error::Error for DriverError {}

impl From<RtError> for DriverError {
    fn from(error: RtError) -> Self {
        match error {
            RtError::Cancelled(reason) => DriverError::Cancelled(reason),
            other => DriverError::Rt(other),
        }
    }
}

const POLL_SLICE: Duration = Duration::from_millis(20);
const READ_CHUNK: usize = 16 * 1024;
const DRAIN_BURST: usize = 64;

/// A program running on a pseudo-terminal whose output is shown on a [`Screen`].
///
/// All waiting is in real time (the child runs in real time); every wait takes a timeout, and a
/// failed wait reports the screen as it was.
#[derive(Debug)]
pub struct PtyDriver {
    pty: Pty,
    screen: Screen,
    transcript: Vec<u8>,
    eof: bool,
}

impl PtyDriver {
    /// Starts `program` with `args` on a terminal of `rows` by `cols` cells, with `TERM` set to
    /// `xterm-256color`.
    pub fn spawn(program: &str, args: &[&str], rows: u16, cols: u16) -> RtResult<PtyDriver> {
        let spec = ChildSpec::new(program)
            .args(args.iter().copied())
            .env("TERM", "xterm-256color");
        PtyDriver::spawn_spec(&spec, rows, cols)
    }

    /// Starts the program of `spec` (its environment as given) on a terminal of `rows` by
    /// `cols` cells.
    pub fn spawn_spec(spec: &ChildSpec, rows: u16, cols: u16) -> RtResult<PtyDriver> {
        let pty = Pty::spawn(spec, rows, cols)?;
        Ok(PtyDriver {
            pty,
            screen: Screen::new(rows, cols),
            transcript: Vec::new(),
            eof: false,
        })
    }

    /// The screen as of the last read.
    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// Everything the program wrote so far, raw.
    pub fn transcript(&self) -> &[u8] {
        &self.transcript
    }

    /// True once the program has closed its terminal.
    pub fn is_eof(&self) -> bool {
        self.eof
    }

    /// Types `keys` into the terminal, as the bytes a keyboard would send (`b"\r"` for Enter,
    /// `b"\x1b[A"` for the up arrow, `b"\x03"` for Ctrl+C).
    pub fn send_keys(&mut self, keys: &[u8]) -> RtResult<()> {
        self.pty.write_all(keys)
    }

    /// Types a string into the terminal.
    pub fn send_str(&mut self, text: &str) -> RtResult<()> {
        self.send_keys(text.as_bytes())
    }

    /// Changes the terminal size; the program gets `SIGWINCH` and the screen is resized.
    pub fn resize(&mut self, rows: u16, cols: u16) -> RtResult<()> {
        self.pty.resize(rows, cols)?;
        self.screen.resize(rows, cols);
        Ok(())
    }

    /// Kills the program's whole process tree.
    pub fn kill(&mut self) -> RtResult<()> {
        self.pty.kill()
    }

    /// Waits up to `timeout` for output, reads what is there (and what arrives in the same burst)
    /// into the screen, answers the terminal queries it contained, and returns the number of
    /// bytes read. `Ok(0)` means nothing came (or the end of the output, see
    /// [`PtyDriver::is_eof`]).
    pub fn pump(&mut self, timeout: Duration) -> RtResult<usize> {
        if self.eof {
            return Ok(0);
        }
        let mut buffer = vec![0_u8; READ_CHUNK];
        let mut total = 0;
        let mut wait = Some(timeout);
        for _ in 0..DRAIN_BURST {
            match self.pty.read_timeout(&mut buffer, wait)? {
                None => break,
                Some(0) => {
                    self.eof = true;
                    break;
                }
                Some(read) => {
                    self.transcript.extend_from_slice(&buffer[..read]);
                    self.screen.feed(&buffer[..read]);
                    total += read;
                    wait = Some(Duration::ZERO);
                }
            }
        }
        let replies = self.screen.take_replies();
        if !replies.is_empty() && !self.eof {
            match self.pty.write_all(&replies) {
                Ok(()) | Err(RtError::Closed) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(total)
    }

    /// Reads until the output has been quiet for `quiet` or `limit` has passed, whichever is
    /// first.
    pub fn settle(&mut self, quiet: Duration, limit: Duration) -> RtResult<()> {
        let deadline = Instant::now() + limit;
        while !self.eof {
            let now = Instant::now();
            if now >= deadline || self.pump(quiet.min(deadline - now))? == 0 {
                break;
            }
        }
        Ok(())
    }

    /// Reads output until `predicate` holds for the screen (checked first, then after every
    /// read) or `timeout` has passed.
    pub fn wait_for(
        &mut self,
        predicate: impl FnMut(&Screen) -> bool,
        timeout: Duration,
    ) -> Result<(), DriverError> {
        self.wait_for_with(predicate, timeout, &CancelToken::new())
    }

    /// [`PtyDriver::wait_for`] that also stops, with `Cancelled`, when `cancel` fires.
    pub fn wait_for_with(
        &mut self,
        mut predicate: impl FnMut(&Screen) -> bool,
        timeout: Duration,
        cancel: &CancelToken,
    ) -> Result<(), DriverError> {
        let started = Instant::now();
        loop {
            cancel.check()?;
            if predicate(&self.screen) {
                return Ok(());
            }
            if self.eof {
                return Err(DriverError::Eof {
                    screen: self.screen.render(),
                });
            }
            let waited = started.elapsed();
            if waited >= timeout {
                return Err(DriverError::Timeout {
                    waited,
                    screen: self.screen.render(),
                });
            }
            self.pump((timeout - waited).min(POLL_SLICE))?;
        }
    }

    /// Waits until some row of the screen contains `needle`.
    pub fn wait_for_text(&mut self, needle: &str, timeout: Duration) -> Result<(), DriverError> {
        self.wait_for(|screen| screen.contains(needle), timeout)
    }

    /// Waits for the program to exit, reading its output meanwhile, and returns how it exited.
    pub fn wait_exit(&mut self, timeout: Duration) -> Result<ChildExit, DriverError> {
        let started = Instant::now();
        loop {
            if let Some(exit) = self.pty.try_wait()? {
                self.settle(Duration::from_millis(30), Duration::from_millis(500))?;
                return Ok(exit);
            }
            let waited = started.elapsed();
            if waited >= timeout {
                return Err(DriverError::Timeout {
                    waited,
                    screen: self.screen.render(),
                });
            }
            self.pump((timeout - waited).min(Duration::from_millis(10)))?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(10);

    fn screen(rows: u16, cols: u16, input: &str) -> Screen {
        let mut screen = Screen::new(rows, cols);
        screen.feed(input.as_bytes());
        screen
    }

    fn rows_of(screen: &Screen) -> Vec<String> {
        (0..screen.rows()).map(|row| screen.row_text(row)).collect()
    }

    // ---- Screen: text, controls, cursor ----

    #[test]
    fn plain_text_cr_lf() {
        let s = screen(3, 10, "ab\r\ncd");
        assert_eq!(rows_of(&s), ["ab", "cd", ""]);
        assert_eq!((s.cursor().row, s.cursor().col), (1, 2));
    }

    #[test]
    fn lf_alone_keeps_the_column_and_cr_alone_rewinds() {
        let s = screen(3, 10, "ab\ncd");
        assert_eq!(rows_of(&s), ["ab", "  cd", ""]);
        let s = screen(2, 10, "hello\rHE");
        assert_eq!(s.row_text(0), "HEllo");
    }

    #[test]
    fn backspace_and_tabs() {
        let s = screen(1, 20, "abc\x08X\tY\tZ");
        assert_eq!(s.row_text(0), "abX     Y       Z");
        let mut s = Screen::new(1, 20);
        s.feed(b"\x1b[3g\x1b[5G\x1bH\x1b[1G\tX");
        assert_eq!(s.row_text(0), "    X");
        s.feed(b"\x1b[2I");
        assert_eq!(s.cursor().col, 19);
    }

    #[test]
    fn cup_cuu_cud_cuf_cub() {
        let s = screen(5, 10, "\x1b[3;5Hx");
        assert_eq!(s.find("x"), Some((2, 4)));
        let s = screen(5, 10, "\x1b[3;5H\x1b[2Aa\x1b[3Bb\x1b[2Cc\x1b[4Dd");
        assert_eq!(s.row_text(0), "    a");
        // b is written at column 5, c at column 8, and d (after CUB 4) overwrites b.
        assert_eq!(s.row_text(3), "     d  c");
        assert_eq!(s.cell(3, 8).map(|c| c.text.as_str()), Some("c"));
        assert_eq!(s.cell(3, 5).map(|c| c.text.as_str()), Some("d"));
        let s = screen(5, 10, "\x1b[99;99Hx\x1b[H\x1b[0A\x1b[0;0Hy");
        assert_eq!(s.find("y"), Some((0, 0)));
        assert_eq!(s.cell(4, 9).map(|c| c.text.as_str()), Some("x"));
    }

    #[test]
    fn cnl_cpl_cha_vpa_hpa_hpr_vpr() {
        let s = screen(
            6,
            10,
            "\x1b[2;4H\x1b[2Eab\x1b[1Fcd\x1b[7Ge\x1b[6df\x1b[2`g\x1b[3ah\x1b[2eI",
        );
        // CNL 2 from row 1 lands on row 3 (ab), CPL 1 goes back to row 2 (cd, then e at column 6),
        // VPA 6 goes to row 5 keeping the column (f at column 7), HPA 2 and HPR 3 move along the
        // row (g at column 1, h at column 5), VPR 2 stops at the last row (I at column 6).
        assert_eq!(s.row_text(3), "ab");
        assert_eq!(s.row_text(2), "cd    e");
        assert_eq!(s.row_text(5), " g   hIf");
    }

    #[test]
    fn deferred_autowrap_like_a_real_terminal() {
        let s = screen(3, 5, "abcdefg");
        assert_eq!(rows_of(&s), ["abcde", "fg", ""]);
        let s = screen(3, 5, "abcde\rX");
        assert_eq!(rows_of(&s), ["Xbcde", "", ""]);
        let s = screen(3, 5, "abcde\x1b[?7lXY");
        assert_eq!(s.row_text(0), "abcdY");
        assert_eq!(s.cursor().col, 4);
        let s = screen(2, 5, "abcde\x1b[Dx");
        assert_eq!(s.row_text(0), "abcxe");
    }

    #[test]
    fn scrolling_at_the_bottom_keeps_scrollback() {
        let s = screen(3, 10, "1\r\n2\r\n3\r\n4\r\n5");
        assert_eq!(rows_of(&s), ["3", "4", "5"]);
        assert_eq!(
            s.scrollback()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["1", "2"]
        );
        let s = screen(2, 10, "a\r\nb\x1b[2J\x1b[3J");
        assert!(s.scrollback().is_empty());
    }

    #[test]
    fn scroll_region_ind_ri_su_sd() {
        let mut s = Screen::new(5, 4);
        s.feed(b"1\r\n2\r\n3\r\n4\r\n5\x1b[2;4r");
        // DECSTBM homes the cursor (to the screen's top left, as origin mode is off).
        assert_eq!((s.cursor().row, s.cursor().col), (0, 0));
        s.feed(b"\x1b[4;1H\n");
        assert_eq!(rows_of(&s), ["1", "3", "4", "", "5"]);
        s.feed(b"\x1b[2;1H\x1bM");
        assert_eq!(rows_of(&s), ["1", "", "3", "4", "5"]);
        s.feed(b"\x1b[1S");
        assert_eq!(rows_of(&s), ["1", "3", "4", "", "5"]);
        s.feed(b"\x1b[1T");
        assert_eq!(rows_of(&s), ["1", "", "3", "4", "5"]);
        assert!(s.scrollback().is_empty());
        s.feed(b"\x1b[r\x1b[5;1H\n");
        assert_eq!(
            s.scrollback()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["1"]
        );
    }

    #[test]
    fn origin_mode_addresses_inside_the_region() {
        let s = screen(6, 6, "\x1b[2;4r\x1b[?6h\x1b[1;1Ha\x1b[9;9Hb");
        assert_eq!(s.find("a"), Some((1, 0)));
        assert_eq!(s.find("b"), Some((3, 5)));
    }

    #[test]
    fn save_and_restore_cursor_with_esc_and_csi() {
        let s = screen(3, 10, "ab\x1b7\x1b[3;8Hxy\x1b8c");
        assert_eq!(s.row_text(0), "abc");
        let s = screen(3, 10, "\x1b[1;31mab\x1b[s\x1b[0m\x1b[2;1Hx\x1b[uc");
        assert_eq!(s.row_text(0), "abc");
        assert_eq!(s.style_at(0, 2).map(|st| st.fg), Some(Color::Indexed(1)));
    }

    // ---- Screen: SGR ----

    #[test]
    fn sgr_attributes_and_basic_colors() {
        let s = screen(
            1,
            20,
            "a\x1b[1;3;4;31;42mb\x1b[22;23;24;39;49mc\x1b[7;9;2;5;8md\x1b[0me",
        );
        let style = |col| s.style_at(0, col).unwrap_or_default();
        assert_eq!(style(0), Style::default());
        assert_eq!(
            style(1).attrs,
            Attrs::BOLD | Attrs::ITALIC | Attrs::UNDERLINE
        );
        assert_eq!(
            (style(1).fg, style(1).bg),
            (Color::Indexed(1), Color::Indexed(2))
        );
        assert_eq!(style(2), Style::default());
        assert_eq!(
            style(3).attrs,
            Attrs::REVERSE | Attrs::STRIKE | Attrs::DIM | Attrs::BLINK | Attrs::HIDDEN
        );
        assert_eq!(style(4), Style::default());
        assert_eq!(style(1).describe(), "bold italic underline fg=1 bg=2");
    }

    #[test]
    fn sgr_bright_256_and_true_colors_in_both_forms() {
        let s = screen(
            1,
            20,
            "\x1b[91;102ma\x1b[38;5;208;48;5;17mb\x1b[38;2;1;2;3;48;2;250;251;252mc\x1b[38:2::9:8:7mD\x1b[48:2:10:20:30mE\x1b[38:5:99mF",
        );
        let style = |col| s.style_at(0, col).unwrap_or_default();
        assert_eq!(
            (style(0).fg, style(0).bg),
            (Color::Indexed(9), Color::Indexed(10))
        );
        assert_eq!(
            (style(1).fg, style(1).bg),
            (Color::Indexed(208), Color::Indexed(17))
        );
        assert_eq!(
            (style(2).fg, style(2).bg),
            (Color::Rgb(1, 2, 3), Color::Rgb(250, 251, 252))
        );
        assert_eq!(style(3).fg, Color::Rgb(9, 8, 7));
        assert_eq!(style(4).bg, Color::Rgb(10, 20, 30));
        assert_eq!(style(5).fg, Color::Indexed(99));
        assert_eq!(style(2).describe(), "fg=#010203 bg=#fafbfc");
    }

    #[test]
    fn sgr_underline_styles_reset_and_unknown_codes() {
        let s = screen(
            1,
            10,
            "\x1b[4:3ma\x1b[4:0mb\x1b[58;5;1mc\x1b[21md\x1b[0m\x1b[mx\x1b[999my\x1b[;;mz",
        );
        let style = |col| s.style_at(0, col).unwrap_or_default();
        assert!(style(0).attrs.contains(Attrs::UNDERLINE));
        assert!(!style(1).attrs.contains(Attrs::UNDERLINE));
        assert_eq!(style(2), Style::default());
        assert!(style(3).attrs.contains(Attrs::UNDERLINE));
        assert_eq!(style(4), Style::default());
        assert_eq!(style(5), Style::default());
        assert_eq!(style(6), Style::default());
    }

    #[test]
    fn truncated_extended_colors_do_not_swallow_the_rest() {
        let s = screen(
            1,
            10,
            "\x1b[38;2;1;2ma\x1b[0m\x1b[38;5mb\x1b[0m\x1b[38;2;5;6;7;1mc",
        );
        assert_eq!(s.style_at(0, 0).map(|st| st.fg), Some(Color::Default));
        assert_eq!(s.style_at(0, 1).map(|st| st.fg), Some(Color::Default));
        let style = s.style_at(0, 2).unwrap_or_default();
        assert_eq!((style.fg, style.attrs), (Color::Rgb(5, 6, 7), Attrs::BOLD));
    }

    // ---- Screen: erase and edit ----

    #[test]
    fn erase_in_line_and_display() {
        let base = "\x1b[1;1Habcdef\x1b[2;1Hghijkl\x1b[3;1Hmnopqr";
        assert_eq!(
            rows_of(&screen(3, 6, &format!("{base}\x1b[2;3H\x1b[K"))),
            ["abcdef", "gh", "mnopqr"]
        );
        assert_eq!(
            rows_of(&screen(3, 6, &format!("{base}\x1b[2;3H\x1b[1K"))),
            ["abcdef", "   jkl", "mnopqr"]
        );
        assert_eq!(
            rows_of(&screen(3, 6, &format!("{base}\x1b[2;3H\x1b[2K"))),
            ["abcdef", "", "mnopqr"]
        );
        assert_eq!(
            rows_of(&screen(3, 6, &format!("{base}\x1b[2;3H\x1b[J"))),
            ["abcdef", "gh", ""]
        );
        assert_eq!(
            rows_of(&screen(3, 6, &format!("{base}\x1b[2;3H\x1b[1J"))),
            ["", "   jkl", "mnopqr"]
        );
        assert_eq!(
            rows_of(&screen(3, 6, &format!("{base}\x1b[2;3H\x1b[2J"))),
            ["", "", ""]
        );
        let s = screen(3, 6, &format!("{base}\x1b[2J"));
        assert_eq!((s.cursor().row, s.cursor().col), (2, 5));
    }

    #[test]
    fn erase_uses_the_current_background() {
        let s = screen(2, 6, "ab\x1b[44m\x1b[K\x1b[0m");
        assert_eq!(s.row_text(0), "ab");
        assert_eq!(s.style_at(0, 1), Some(Style::default()));
        assert_eq!(s.style_at(0, 2).map(|st| st.bg), Some(Color::Indexed(4)));
        assert_eq!(s.style_at(0, 5).map(|st| st.bg), Some(Color::Indexed(4)));
        let s = screen(2, 4, "\x1b[41m\x1b[2J");
        assert_eq!(s.style_at(1, 3).map(|st| st.bg), Some(Color::Indexed(1)));
    }

    #[test]
    fn ech_ich_dch_edit_the_row_in_place() {
        assert_eq!(
            screen(1, 8, "abcdefgh\x1b[1;3H\x1b[3X").row_text(0),
            "ab   fgh"
        );
        assert_eq!(
            screen(1, 8, "abcdefgh\x1b[1;3H\x1b[2@").row_text(0),
            "ab  cdef"
        );
        assert_eq!(
            screen(1, 8, "abcdefgh\x1b[1;3H\x1b[2P").row_text(0),
            "abefgh"
        );
        assert_eq!(screen(1, 8, "abcdefgh\x1b[1;3H\x1b[99P").row_text(0), "ab");
        assert_eq!(screen(1, 8, "abcdefgh\x1b[1;3H\x1b[99@").row_text(0), "ab");
    }

    #[test]
    fn il_and_dl_work_inside_the_scroll_region_only() {
        let mut s = Screen::new(5, 3);
        s.feed(b"1\r\n2\r\n3\r\n4\r\n5\x1b[2;4r\x1b[2;1H\x1b[L");
        assert_eq!(rows_of(&s), ["1", "", "2", "3", "5"]);
        s.feed(b"\x1b[M\x1b[M");
        assert_eq!(rows_of(&s), ["1", "3", "", "", "5"]);
        s.feed(b"\x1b[5;1H\x1b[L");
        assert_eq!(rows_of(&s), ["1", "3", "", "", "5"]);
        assert!(s.scrollback().is_empty());
    }

    #[test]
    fn insert_mode_shifts_text_right() {
        let s = screen(1, 6, "abcd\x1b[1;2H\x1b[4hXY\x1b[4lZ");
        assert_eq!(s.row_text(0), "aXYZcd");
    }

    // ---- Screen: alternate screen, modes, title ----

    #[test]
    fn alternate_screen_1049_saves_and_restores() {
        let mut s = screen(3, 12, "main text\x1b[2;3H");
        s.feed(b"\x1b[?1049h");
        assert!(s.is_alt_screen());
        assert_eq!(s.render(), "");
        s.feed(b"\x1b[Halt\x1b[3;1Hbottom");
        assert_eq!(s.render(), "alt\n\nbottom");
        s.feed(b"\x1b[?1049l");
        assert!(!s.is_alt_screen());
        assert_eq!(s.render(), "main text");
        assert_eq!((s.cursor().row, s.cursor().col), (1, 2));
        s.feed(b"\x1b[?1049h");
        assert_eq!(s.render(), "");
    }

    #[test]
    fn alternate_screen_has_no_scrollback_and_47_keeps_its_content() {
        let mut s = Screen::new(2, 5);
        s.feed(b"\x1b[?47h1\r\n2\r\n3");
        assert!(s.scrollback().is_empty());
        s.feed(b"\x1b[?47l\x1b[?47h");
        assert_eq!(s.render(), "2\n3");
        s.feed(b"\x1b[?1047l\x1b[?1047h");
        assert_eq!(s.render(), "");
    }

    #[test]
    fn cursor_visibility_and_mode_tracking() {
        let mut s = Screen::new(2, 5);
        assert!(s.cursor().visible);
        s.feed(b"\x1b[?25l\x1b[?2004h\x1b[?1h\x1b[?1004h\x1b[?1000;1002;1003;1006h\x1b[?2026h");
        assert!(!s.cursor().visible);
        let m = s.modes().clone();
        assert!(m.bracketed_paste && m.application_cursor_keys && m.focus_events);
        assert!(
            m.mouse_press && m.mouse_drag && m.mouse_motion && m.mouse_sgr && m.synchronized_output
        );
        s.feed(b"\x1b[?25h\x1b[?2004l\x1b[?1000l\x1b[?2026l");
        assert!(s.cursor().visible && !s.modes().bracketed_paste && !s.modes().mouse_press);
        assert!(!s.modes().synchronized_output && s.modes().mouse_drag);
    }

    #[test]
    fn titles_bells_and_skipped_strings() {
        let mut s = Screen::new(2, 20);
        s.feed(b"\x1b]0;first title\x07a\x1b]2;second\x1b\\b");
        assert_eq!(s.title(), Some("second"));
        assert_eq!(s.row_text(0), "ab");
        s.feed(b"\x07\x07\x1bP1;2|payload\x1b\\c\x1b_apc data\x1b\\d\x1b]8;;http://x\x07e\x1b]52;c;AAAA\x07f");
        assert_eq!(s.bell_count(), 2);
        assert_eq!(s.row_text(0), "abcdef");
        s.feed("\x1b]2;t\u{e9}\u{1F600}\x07".as_bytes());
        assert_eq!(s.title(), Some("t\u{e9}\u{1F600}"));
    }

    #[test]
    fn unfinished_and_cancelled_sequences_do_not_leak_into_the_text() {
        let s = screen(
            1,
            20,
            "a\x1b[12\x18b\x1b[1;\x1ac\x1b[3\x1b[Hd\x1b]0;x\x18e\x1b(Bf\x1b#8",
        );
        assert_eq!(s.row_text(0), "EEEEEEEEEEEEEEEEEEEE");
        let s = screen(
            1,
            20,
            "a\x1b[12\x18b\x1b[1;\x1ac\x1b[3\x1b[Hd\x1b]0;x\x18e\x1b(Bf",
        );
        // Each cancelled string leaves no trace; the unfinished CSI before `H` is restarted by
        // the ESC, so `H` homes the cursor and d, e and f overwrite a, b and c.
        assert_eq!(s.row_text(0), "def");
    }

    #[test]
    fn c0_controls_inside_a_csi_sequence_are_executed() {
        let s = screen(2, 10, "ab\x1b[1\r;2Hc");
        // CR runs inside the sequence, then CUP 1;2 puts c over b.
        assert_eq!(s.row_text(0), "ac");
        assert_eq!(s.find("c"), Some((0, 1)));
    }

    #[test]
    fn ris_resets_everything_but_the_size() {
        let mut s = screen(3, 8, "\x1b[1;31mtext\x1b[?25l\x1b[2;3r\x1b]0;t\x07\x1bc");
        assert_eq!(s.render(), "");
        assert!(s.cursor().visible);
        assert_eq!((s.rows(), s.cols()), (3, 8));
        s.feed(b"x");
        assert_eq!(s.style_at(0, 0), Some(Style::default()));
    }

    #[test]
    fn decaln_fills_the_screen() {
        assert_eq!(screen(2, 3, "\x1b#8").text(), "EEE\nEEE");
    }

    // ---- Screen: replies ----

    #[test]
    fn terminal_queries_are_answered() {
        let mut s = Screen::new(10, 40);
        s.feed(b"\x1b[3;7H\x1b[6n\x1b[5n\x1b[c\x1b[?6n");
        assert_eq!(s.take_replies(), b"\x1b[3;7R\x1b[0n\x1b[?62;22c\x1b[?3;7R");
        assert!(s.take_replies().is_empty());
        s.feed(b"\x1b]11;?\x07\x1b]10;?\x1b\\");
        assert_eq!(
            s.take_replies(),
            b"\x1b]11;rgb:0000/0000/0000\x07\x1b]10;rgb:ffff/ffff/ffff\x1b\\"
        );
        s.set_default_colors((0x10, 0x20, 0x30), (0xaa, 0xbb, 0xcc));
        s.feed(b"\x1b]11;?\x07");
        assert_eq!(s.take_replies(), b"\x1b]11;rgb:aaaa/bbbb/cccc\x07");
        s.feed(b"\x1b[2;4r\x1b[?6h\x1b[2;3H\x1b[6n");
        assert_eq!(s.take_replies(), b"\x1b[2;3R");
    }

    // ---- Screen: UTF-8 and widths ----

    #[test]
    fn utf8_is_decoded_in_any_chunking() {
        let text = "h\u{e9}llo \u{4f60}\u{597d} \u{1F600} \u{2500}\u{2588}";
        let whole = screen(1, 40, text);
        let mut bytewise = Screen::new(1, 40);
        for byte in text.as_bytes() {
            bytewise.feed(std::slice::from_ref(byte));
        }
        assert_eq!(whole.row_text(0), text);
        assert_eq!(bytewise.row_text(0), text);
        assert_eq!(whole.cursor(), bytewise.cursor());
    }

    #[test]
    fn invalid_utf8_becomes_replacement_characters() {
        let mut s = Screen::new(1, 20);
        s.feed(b"a\xffb\xc3(c\xe4\xbdd\xf8e\x80f\xe2\x82");
        s.feed(b"\xacg");
        assert_eq!(
            s.row_text(0),
            "a\u{FFFD}b\u{FFFD}(c\u{FFFD}d\u{FFFD}e\u{FFFD}f\u{20AC}g"
        );
        let mut s = Screen::new(1, 20);
        s.feed(b"\xed\xa0\x80x\xc0\xafy");
        assert_eq!(s.row_text(0), "\u{FFFD}x\u{FFFD}\u{FFFD}y");
    }

    #[test]
    fn character_widths() {
        for (c, width) in [
            ('a', 1),
            ('\u{e9}', 1),
            ('\u{4f60}', 2),
            ('\u{ac00}', 2),
            ('\u{ff21}', 2),
            ('\u{ff71}', 1),
            ('\u{1F600}', 2),
            ('\u{2500}', 1),
            ('\u{2588}', 1),
            ('\u{2026}', 1),
            ('\u{0301}', 0),
            ('\u{200d}', 0),
            ('\u{fe0f}', 0),
            ('\u{20ac}', 1),
            ('\u{3000}', 2),
            ('\u{1F1E6}', 1),
            ('\u{0}', 0),
        ] {
            assert_eq!(char_width(c), width, "U+{:04X}", u32::from(c));
        }
    }

    #[test]
    fn wide_characters_take_two_cells() {
        let s = screen(1, 10, "a\u{4f60}b");
        assert_eq!(
            s.cell(0, 1).map(|c| (c.text.as_str(), c.width)),
            Some(("\u{4f60}", 2))
        );
        assert_eq!(
            s.cell(0, 2).map(|c| (c.text.as_str(), c.width)),
            Some(("", 0))
        );
        assert_eq!(s.find("b"), Some((0, 3)));
        assert_eq!(s.row_text(0), "a\u{4f60}b");
        assert_eq!(s.cursor().col, 4);
    }

    #[test]
    fn overwriting_half_a_wide_character_blanks_the_other_half() {
        let s = screen(1, 6, "\u{4f60}\u{597d}\x1b[1;2Hx");
        assert_eq!(s.row_text(0), " x\u{597d}");
        let s = screen(1, 6, "\u{4f60}\u{597d}\x1b[1;4Hx");
        assert_eq!(s.row_text(0), "\u{4f60} x");
        let s = screen(1, 6, "\u{4f60}\u{597d}\x1b[1;2H\x1b[K");
        assert_eq!(s.row_text(0), "");
        let s = screen(1, 6, "\u{4f60}\u{597d}\x1b[1;2H\x1b[X");
        assert_eq!(s.row_text(0), "  \u{597d}");
    }

    #[test]
    fn a_wide_character_that_does_not_fit_wraps() {
        let s = screen(2, 5, "abcd\u{4f60}");
        assert_eq!(rows_of(&s), ["abcd", "\u{4f60}"]);
        let s = screen(2, 5, "abcd\x1b[?7l\u{4f60}x");
        assert_eq!(s.row_text(0), "abcdx");
        let s = screen(2, 4, "ab\u{4f60}");
        assert_eq!(s.row_text(0), "ab\u{4f60}");
        assert_eq!(s.cursor().col, 3);
        let s = screen(2, 4, "ab\u{4f60}c");
        assert_eq!(rows_of(&s), ["ab\u{4f60}", "c"]);
    }

    #[test]
    fn combining_marks_zwj_sequences_variation_selectors_and_flags_share_a_cell() {
        let s = screen(1, 20, "e\u{301}x");
        assert_eq!(s.cell(0, 0).map(|c| c.text.as_str()), Some("e\u{301}"));
        assert_eq!(s.find("x"), Some((0, 1)));
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        let s = screen(1, 20, &format!("{family}x"));
        assert_eq!(
            s.cell(0, 0).map(|c| (c.text.as_str(), c.width)),
            Some((family, 2))
        );
        assert_eq!(s.find("x"), Some((0, 2)));
        let s = screen(1, 20, "\u{2764}\u{fe0f}x");
        assert_eq!(
            s.cell(0, 0).map(|c| (c.text.as_str(), c.width)),
            Some(("\u{2764}\u{fe0f}", 2))
        );
        assert_eq!(s.find("x"), Some((0, 2)));
        let s = screen(1, 20, "\u{1F44D}\u{1F3FD}x");
        assert_eq!(
            s.cell(0, 0).map(|c| (c.text.as_str(), c.width)),
            Some(("\u{1F44D}\u{1F3FD}", 2))
        );
        assert_eq!(s.find("x"), Some((0, 2)));
        let s = screen(1, 20, "\u{1F1EB}\u{1F1F7}x");
        assert_eq!(
            s.cell(0, 0).map(|c| (c.text.as_str(), c.width)),
            Some(("\u{1F1EB}\u{1F1F7}", 2))
        );
        assert_eq!(s.find("x"), Some((0, 2)));
        let s = screen(1, 20, "\u{301}a");
        assert_eq!(s.row_text(0), "a");
    }

    #[test]
    fn find_reports_cells_not_bytes() {
        let s = screen(2, 20, "\u{4f60}\u{597d}ab\r\n\u{e9}\u{e9}cd");
        assert_eq!(s.find("ab"), Some((0, 4)));
        assert_eq!(s.find("cd"), Some((1, 2)));
        assert_eq!(s.find("zz"), None);
        assert!(s.contains("\u{597d}"));
    }

    // ---- Screen: resize and rendering ----

    #[test]
    fn resize_cuts_pads_and_clamps() {
        let mut s = screen(
            3,
            6,
            "\x1b[2;3r\x1b[1;1Habcdef\r\nghijkl\r\nmnopqr\x1b[3;6H",
        );
        s.resize(2, 4);
        assert_eq!(rows_of(&s), ["abcd", "ghij"]);
        assert_eq!((s.cursor().row, s.cursor().col), (1, 3));
        s.resize(4, 8);
        assert_eq!(rows_of(&s), ["abcd", "ghij", "", ""]);
        s.feed(b"\x1b[4;1H\n\n");
        assert_eq!(s.scrollback().len(), 2);
        let mut wide = screen(1, 6, "ab\u{4f60}");
        wide.resize(1, 3);
        assert_eq!(wide.row_text(0), "ab");
    }

    #[test]
    fn render_drops_trailing_blank_rows_and_trailing_spaces() {
        let s = screen(5, 10, "a  \r\n\r\nb  \x1b[44m  ");
        assert_eq!(s.render(), "a\n\nb");
        assert_eq!(s.text(), "a\n\nb\n\n");
        assert_eq!(screen(2, 4, "").render(), "");
    }

    #[test]
    fn render_styled_lists_runs_of_styled_cells() {
        let s = screen(
            3,
            12,
            "\x1b[1mHi\x1b[0m there\r\n\x1b[38;5;196;48;2;1;2;3mred\x1b[0m",
        );
        assert_eq!(
            s.render_styled(),
            "Hi there\nred\n--- styles\n0:0-1 bold\n1:0-2 fg=196 bg=#010203"
        );
        assert_eq!(screen(1, 4, "ab").render_styled(), "ab");
    }

    #[test]
    fn render_full_adds_the_cursor_line() {
        let s = screen(3, 12, "ab\x1b[?25l");
        assert_eq!(s.render_full(), "ab\n--- cursor 0,2 hidden");
        let s = screen(3, 12, "\x1b[?1049hxy");
        assert_eq!(s.render_full(), "xy\n--- cursor 0,2 visible alt");
    }

    #[test]
    fn a_full_screen_frame_reads_back_as_text() {
        let frame = "\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H\x1b[1m Title \x1b[0m\
\x1b[3;1H\u{250c}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2510}\
\x1b[4;1H\u{2502}\x1b[7m hi \x1b[27m  \u{2502}\
\x1b[5;1H\u{2514}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2518}\
\x1b[7;1H\x1b[2K\x1b[38;5;244mstatus\x1b[0m\x1b[?25h";
        let s = screen(7, 20, frame);
        assert_eq!(
            s.render_full(),
            " Title\n\n\u{250c}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2510}\n\u{2502} hi   \u{2502}\n\u{2514}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2518}\n\nstatus\n--- styles\n0:0-6 bold\n3:1-4 reverse\n6:0-5 fg=244\n--- cursor 6,6 visible alt"
        );
    }

    // ---- PtyDriver: real programs ----

    fn sh(script: &str, rows: u16, cols: u16) -> PtyDriver {
        PtyDriver::spawn("/bin/sh", &["-c", script], rows, cols)
            .unwrap_or_else(|e| panic!("cannot start /bin/sh: {e}"))
    }

    #[test]
    fn a_program_draws_with_cursor_addressing_and_colors() {
        let mut driver = sh(
            r"printf '\033[2J\033[3;5Hhello\033[1;1H\033[1;31mred\033[0m \033[7mrev\033[0m\n'",
            6,
            30,
        );
        assert!(driver.wait_for_text("hello", LONG).is_ok());
        assert!(
            driver
                .wait_exit(LONG)
                .is_ok_and(|exit| exit.status == Some(0))
        );
        let screen = driver.screen();
        assert_eq!(screen.row_text(0), "red rev");
        assert_eq!(screen.row_text(2), "    hello");
        let red = screen.style_at(0, 0).unwrap_or_default();
        assert_eq!((red.fg, red.attrs), (Color::Indexed(1), Attrs::BOLD));
        assert_eq!(screen.style_at(0, 3), Some(Style::default()));
        assert!(
            screen
                .style_at(0, 4)
                .is_some_and(|s| s.attrs.contains(Attrs::REVERSE))
        );
        assert!(!driver.transcript().is_empty());
    }

    #[test]
    fn typed_keys_are_echoed_and_read_by_cat() {
        let mut driver = PtyDriver::spawn("cat", &[], 5, 30).unwrap_or_else(|e| panic!("{e}"));
        assert!(driver.send_str("hello").is_ok());
        assert!(driver.wait_for_text("hello", LONG).is_ok());
        assert!(driver.send_keys(b"\r").is_ok());
        assert!(
            driver
                .wait_for(
                    |s| s.row_text(0) == "hello" && s.row_text(1) == "hello",
                    LONG
                )
                .is_ok()
        );
        assert_eq!(
            (driver.screen().cursor().row, driver.screen().cursor().col),
            (2, 0)
        );
        assert!(driver.send_keys(b"\x04").is_ok());
        assert!(
            driver
                .wait_exit(LONG)
                .is_ok_and(|exit| exit.status == Some(0))
        );
    }

    #[test]
    fn a_full_screen_program_switches_to_the_alternate_screen_and_back() {
        let script = r"printf 'main\n'; printf '\033[?1049h\033[2J\033[1;1Halt screen'; read x; printf '\033[?1049l'";
        let mut driver = sh(script, 5, 30);
        assert!(
            driver
                .wait_for(|s| s.is_alt_screen() && s.contains("alt screen"), LONG)
                .is_ok()
        );
        assert_eq!(driver.screen().render(), "alt screen");
        assert!(driver.send_keys(b"\r").is_ok());
        assert!(driver.wait_for(|s| !s.is_alt_screen(), LONG).is_ok());
        assert!(driver.wait_exit(LONG).is_ok());
        assert_eq!(driver.screen().row_text(0), "main");
    }

    #[test]
    fn resizing_reaches_the_program() {
        let mut driver = sh("stty size; read x; stty size", 24, 80);
        assert!(driver.wait_for_text("24 80", LONG).is_ok());
        assert!(driver.resize(10, 40).is_ok());
        assert_eq!((driver.screen().rows(), driver.screen().cols()), (10, 40));
        assert!(driver.send_keys(b"\r").is_ok());
        assert!(driver.wait_for_text("10 40", LONG).is_ok());
        assert!(driver.wait_exit(LONG).is_ok());
    }

    #[test]
    fn terminal_queries_of_the_program_are_answered() {
        let script = r"stty raw -echo; printf '\033[2;5H\033[6n'; head -c 6 | od -An -c";
        let mut driver = sh(script, 8, 40);
        assert!(
            driver
                .wait_for(|s| s.contains("[   2   ;   5   R"), LONG)
                .is_ok()
        );
        assert!(driver.wait_exit(LONG).is_ok());
    }

    #[test]
    fn a_wait_that_cannot_succeed_reports_the_screen() {
        let mut driver = sh("printf 'only this'; sleep 5", 3, 20);
        assert!(driver.wait_for_text("only this", LONG).is_ok());
        let error = driver.wait_for_text("never", Duration::from_millis(60));
        match error {
            Err(DriverError::Timeout { waited, screen }) => {
                assert!(waited >= Duration::from_millis(60));
                assert_eq!(screen, "only this");
            }
            other => panic!("expected a timeout, got {other:?}"),
        }
        assert!(driver.kill().is_ok());
        assert!(
            driver
                .wait_exit(LONG)
                .is_ok_and(|exit| exit.signal.is_some())
        );
    }

    #[test]
    fn a_program_that_exits_ends_the_wait_with_eof() {
        let mut driver = sh("printf 'bye'", 3, 20);
        let result = driver.wait_for_text("nothing like this", LONG);
        match result {
            Err(DriverError::Eof { screen }) => assert_eq!(screen, "bye"),
            other => panic!("expected eof, got {other:?}"),
        }
        assert!(driver.is_eof());
        assert_eq!(driver.pump(Duration::from_millis(5)).ok(), Some(0));
    }

    #[test]
    fn cancelling_stops_a_wait() {
        let mut driver = sh("sleep 5", 3, 20);
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::User);
        let result = driver.wait_for_with(|_| false, LONG, &cancel);
        assert!(matches!(
            result,
            Err(DriverError::Cancelled(CancelReason::User))
        ));
        assert!(driver.kill().is_ok());
    }

    #[test]
    fn settle_reads_until_the_output_goes_quiet() {
        let mut driver = sh("printf 'one\\n'; printf 'two\\n'", 4, 20);
        assert!(driver.settle(Duration::from_millis(100), LONG).is_ok());
        assert!(driver.wait_exit(LONG).is_ok());
        assert_eq!(driver.screen().render(), "one\ntwo");
    }

    #[test]
    fn spawn_errors_are_reported() {
        assert!(PtyDriver::spawn("/definitely/not/a/program", &[], 3, 10).is_err());
    }

    #[test]
    fn driver_errors_display_the_screen() {
        let text = DriverError::Timeout {
            waited: Duration::from_millis(5),
            screen: "abc".into(),
        }
        .to_string();
        assert!(text.contains("5ms") && text.ends_with("abc"));
        let text = DriverError::Eof {
            screen: "xyz".into(),
        }
        .to_string();
        assert!(text.ends_with("xyz"));
        assert!(
            DriverError::Cancelled(CancelReason::User)
                .to_string()
                .contains("cancelled")
        );
        assert!(matches!(
            DriverError::from(RtError::Closed),
            DriverError::Rt(RtError::Closed)
        ));
    }
}
