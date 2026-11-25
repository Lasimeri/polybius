//! Turning the difference between two grids into terminal output.
//!
//! [`diff`] writes the cursor moves, SGR changes and text that turn what the terminal shows
//! (`prev`) into `next`; [`full`] repaints everything after erasing the screen. The output
//! assumes that the terminal pen is the default style when it starts, and it leaves the pen at
//! the default style when it ends; the cursor position at the start is treated as unknown.
//!
//! Rules of the emitter:
//!
//! - Only cells that differ are written. The second half of a wide cluster is never written on
//!   its own: the wide cluster is written once, at its first cell.
//! - Between two changed cells of one row the cursor is moved with the cheapest of CUF/CUB, CHA
//!   and CUP, or, when it is not more bytes, the unchanged cells in between are written again.
//! - A run of cells that are all default blanks up to the end of a row is erased with EL when
//!   that is cheaper than writing the changed cells one by one. The pen is reset to the default
//!   style first, because EL fills with the current background (back colour erase).
//! - A cell in the last column leaves the terminal in the deferred-wrap state, so the cursor
//!   position is unknown afterwards and the next write starts with an absolute move. The same
//!   holds after a wide multi-codepoint cluster (an emoji sequence), because terminals disagree
//!   on its width and an absolute move re-synchronises them.
//! - The text cursor of the grid ([`Grid::cursor`]) is hidden while cells are written (only when
//!   it was visible) and shown at its position afterwards.
//! - Colours are written for the given [`ColorDepth`]; [`Color::Rgb`] needs `TrueColor`.

use crate::cell::{Attrs, Cell, Color, ColorDepth, Style};
use crate::grid::Grid;

/// Options of the emitter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffOptions {
    /// The colour depth of the terminal; colours deeper than that are approximated.
    pub color: ColorDepth,
}

const RESET: &[u8] = b"\x1b[0m";
const HIDE_CURSOR: &[u8] = b"\x1b[?25l";
const SHOW_CURSOR: &[u8] = b"\x1b[?25h";
const ERASE_TO_EOL: &[u8] = b"\x1b[K";
const HOME_AND_ERASE_ALL: &[u8] = b"\x1b[H\x1b[2J";

/// Appends to `out` the bytes that turn the screen shown as `prev` into `next`, with true colour.
/// When the sizes differ this is a [`full`] repaint. Appends nothing when nothing differs.
pub fn diff(prev: &Grid, next: &Grid, out: &mut Vec<u8>) {
    diff_with(prev, next, out, &DiffOptions::default());
}

/// [`diff`] with options.
pub fn diff_with(prev: &Grid, next: &Grid, out: &mut Vec<u8>, options: &DiffOptions) {
    if prev.size() != next.size() {
        full_with(next, out, options);
        return;
    }
    let mut painter = Painter::new(out, options.color, prev.cursor().is_some());
    painter.paint(prev, next);
    painter.finish(prev.cursor(), next.cursor());
}

/// Appends to `out` the bytes that erase the screen and draw `next` from scratch, with true
/// colour. Use it for the first frame and after a resize, when the screen content is unknown.
pub fn full(next: &Grid, out: &mut Vec<u8>) {
    full_with(next, out, &DiffOptions::default());
}

/// [`full`] with options.
pub fn full_with(next: &Grid, out: &mut Vec<u8>, options: &DiffOptions) {
    out.extend_from_slice(RESET);
    out.extend_from_slice(HIDE_CURSOR);
    out.extend_from_slice(HOME_AND_ERASE_ALL);
    let blank = Grid::new(next.cols(), next.rows());
    let mut painter = Painter::new(out, options.color, false);
    painter.pos = Some((0, 0));
    painter.paint(&blank, next);
    painter.finish(None, next.cursor());
}

/// The writer state: what the terminal's pen and cursor are after the bytes written so far.
struct Painter<'a> {
    out: &'a mut Vec<u8>,
    depth: ColorDepth,
    /// The SGR state of the terminal (already reduced to the colour depth).
    pen: Style,
    /// Cursor position when known (column, row).
    pos: Option<(u16, u16)>,
    cursor_visible: bool,
    /// True once a cell or an erase was written.
    wrote: bool,
    cols: u16,
    scratch: Vec<u8>,
}

impl<'a> Painter<'a> {
    fn new(out: &'a mut Vec<u8>, depth: ColorDepth, cursor_visible: bool) -> Painter<'a> {
        Painter {
            out,
            depth,
            pen: Style::DEFAULT,
            pos: None,
            cursor_visible,
            wrote: false,
            cols: 0,
            scratch: Vec::new(),
        }
    }

    fn paint(&mut self, prev: &Grid, next: &Grid) {
        self.cols = next.cols();
        for y in 0..next.rows() {
            self.paint_row(prev.row(y), next.row(y), y);
        }
    }

    fn paint_row(&mut self, prev: &[Cell], next: &[Cell], y: u16) {
        let cols = next.len();
        let tail = blank_tail_start(next);
        let mut x = 0usize;
        while x < cols {
            let cell = &next[x];
            if cell.width == 0 {
                x += 1;
                continue;
            }
            if prev[x] == *cell {
                x += usize::from(cell.width);
                continue;
            }
            if x >= tail {
                let changed = (x..cols).filter(|&i| prev[i] != next[i]).count();
                let erase_cost = ERASE_TO_EOL.len() + if self.pen.is_default() { 0 } else { 4 };
                if erase_cost < changed {
                    self.erase_to_end_of_row(x, y);
                    return;
                }
            }
            self.hide_cursor_once();
            self.reach(next, x, y);
            self.put_cell(cell);
            x += usize::from(cell.width);
        }
    }

    fn hide_cursor_once(&mut self) {
        if self.cursor_visible {
            self.out.extend_from_slice(HIDE_CURSOR);
            self.cursor_visible = false;
        }
    }

    fn reduce(&self, style: Style) -> Style {
        Style {
            fg: style.fg.downgrade(self.depth),
            bg: style.bg.downgrade(self.depth),
            attrs: style.attrs,
        }
    }

    fn set_pen(&mut self, style: Style) {
        let target = self.reduce(style);
        if target != self.pen {
            write_sgr(self.out, self.pen, target);
            self.pen = target;
        }
    }

    fn erase_to_end_of_row(&mut self, x: usize, y: u16) {
        self.hide_cursor_once();
        self.goto(x as u16, y);
        self.set_pen(Style::DEFAULT);
        self.out.extend_from_slice(ERASE_TO_EOL);
        self.wrote = true;
    }

    /// Moves the cursor to column `x` of row `y` with the cheapest sequence.
    fn goto(&mut self, x: u16, y: u16) {
        let target = (x, y);
        if self.pos != Some(target) {
            match self.pos {
                Some((px, py)) if py == y => self.move_in_row(px, x),
                _ => write_cup(self.out, x, y),
            }
        }
        self.pos = Some(target);
    }

    fn move_in_row(&mut self, from: u16, to: u16) {
        let distance = usize::from(from.abs_diff(to));
        let relative = cursor_step_len(distance);
        let absolute = cha_len(to);
        if relative <= absolute {
            write_csi_number(
                self.out,
                distance,
                if to > from { b'C' } else { b'D' },
                true,
            );
        } else {
            write_cha(self.out, to);
        }
    }

    /// Brings the cursor to column `x` of row `y`. When the cursor is on the same row to the
    /// left, and writing the unchanged cells in between is not more bytes than moving, writes
    /// them again instead.
    fn reach(&mut self, row: &[Cell], x: usize, y: u16) {
        if let Some((px, py)) = self.pos
            && py == y
            && usize::from(px) < x
        {
            let from = usize::from(px);
            let move_cost = cursor_step_len(x - from).min(cha_len(x as u16));
            if x - from <= move_cost
                && let Some(cost) = self.rewrite_cost(&row[from..x])
                && cost <= move_cost
            {
                for cell in row[from..x].iter().filter(|cell| cell.width != 0) {
                    self.put_cell(cell);
                }
                return;
            }
        }
        self.goto(x as u16, y);
    }

    /// Bytes needed to write `cells` again from the current pen, or `None` when that would not
    /// keep the cursor position known.
    fn rewrite_cost(&mut self, cells: &[Cell]) -> Option<usize> {
        let mut pen = self.pen;
        let mut cost = 0usize;
        for cell in cells.iter().filter(|c| c.width != 0) {
            if is_risky(cell) {
                return None;
            }
            let target = self.reduce(cell.style);
            if target != pen {
                self.scratch.clear();
                write_sgr(&mut self.scratch, pen, target);
                cost += self.scratch.len();
                pen = target;
            }
            cost += cell.text().len();
        }
        Some(cost)
    }

    /// Writes one cell (a cluster of width 1 or 2) at the cursor.
    fn put_cell(&mut self, cell: &Cell) {
        self.set_pen(cell.style);
        self.out.extend_from_slice(cell.text().as_bytes());
        self.wrote = true;
        self.pos = match self.pos {
            Some((px, py)) => {
                let next_x = px + u16::from(cell.width);
                if next_x >= self.cols || is_risky(cell) {
                    None
                } else {
                    Some((next_x, py))
                }
            }
            None => None,
        };
    }

    /// Resets the pen and settles the text cursor: shown at `next`'s position, or hidden.
    fn finish(&mut self, prev_cursor: Option<(u16, u16)>, next_cursor: Option<(u16, u16)>) {
        if !self.pen.is_default() {
            self.out.extend_from_slice(RESET);
            self.pen = Style::DEFAULT;
        }
        match next_cursor {
            Some((x, y)) => {
                if self.wrote || prev_cursor != next_cursor || !self.cursor_visible {
                    self.goto(x, y);
                }
                if !self.cursor_visible {
                    self.out.extend_from_slice(SHOW_CURSOR);
                    self.cursor_visible = true;
                }
            }
            None => {
                if self.cursor_visible {
                    self.out.extend_from_slice(HIDE_CURSOR);
                    self.cursor_visible = false;
                }
            }
        }
    }
}

/// The first column from which every cell of the row is a default blank (the row length when the
/// last cell is not).
fn blank_tail_start(row: &[Cell]) -> usize {
    let blank = Cell::default();
    let mut start = row.len();
    while start > 0 && row[start - 1] == blank {
        start -= 1;
    }
    start
}

/// A wide cluster of several code points: terminals disagree on how wide they draw it.
fn is_risky(cell: &Cell) -> bool {
    cell.width == 2 && cell.text().chars().nth(1).is_some()
}

fn decimal_digits(mut n: usize) -> usize {
    let mut digits = 1;
    while n >= 10 {
        n /= 10;
        digits += 1;
    }
    digits
}

/// Length of CUF or CUB for a distance of `n` columns (the parameter 1 is left out).
fn cursor_step_len(n: usize) -> usize {
    if n == 1 { 3 } else { 3 + decimal_digits(n) }
}

/// Length of CHA to column `x` (zero-based; column 1 is left out).
fn cha_len(x: u16) -> usize {
    if x == 0 {
        3
    } else {
        3 + decimal_digits(usize::from(x) + 1)
    }
}

fn push_decimal(out: &mut Vec<u8>, mut n: usize) {
    let mut digits = [0u8; 20];
    let mut at = digits.len();
    loop {
        at -= 1;
        digits[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[at..]);
}

/// `ESC [ n final`, with the parameter left out when `omit_one` and `n == 1`.
fn write_csi_number(out: &mut Vec<u8>, n: usize, final_byte: u8, omit_one: bool) {
    out.extend_from_slice(b"\x1b[");
    if !(omit_one && n == 1) {
        push_decimal(out, n);
    }
    out.push(final_byte);
}

fn write_cha(out: &mut Vec<u8>, x: u16) {
    out.extend_from_slice(b"\x1b[");
    if x > 0 {
        push_decimal(out, usize::from(x) + 1);
    }
    out.push(b'G');
}

fn write_cup(out: &mut Vec<u8>, x: u16, y: u16) {
    out.extend_from_slice(b"\x1b[");
    if y > 0 || x > 0 {
        push_decimal(out, usize::from(y) + 1);
    }
    if x > 0 {
        out.push(b';');
        push_decimal(out, usize::from(x) + 1);
    }
    out.push(b'H');
}

fn push_color_params(params: &mut Vec<u8>, color: Color, foreground: bool) {
    let (base, bright_base, extended) = if foreground {
        (30, 90, 38)
    } else {
        (40, 100, 48)
    };
    match color {
        Color::Default => push_decimal(params, if foreground { 39 } else { 49 }),
        Color::Indexed(n) if n < 8 => push_decimal(params, base + usize::from(n)),
        Color::Indexed(n) if n < 16 => push_decimal(params, bright_base + usize::from(n) - 8),
        Color::Indexed(n) => {
            push_decimal(params, extended);
            params.extend_from_slice(b";5;");
            push_decimal(params, usize::from(n));
        }
        Color::Rgb(r, g, b) => {
            push_decimal(params, extended);
            params.extend_from_slice(b";2;");
            push_decimal(params, usize::from(r));
            params.push(b';');
            push_decimal(params, usize::from(g));
            params.push(b';');
            push_decimal(params, usize::from(b));
        }
    }
}

fn push_param(params: &mut Vec<u8>) {
    if !params.is_empty() {
        params.push(b';');
    }
}

const ATTR_CODES: [(Attrs, usize); 6] = [
    (Attrs::BOLD, 1),
    (Attrs::DIM, 2),
    (Attrs::ITALIC, 3),
    (Attrs::UNDERLINE, 4),
    (Attrs::REVERSE, 7),
    (Attrs::STRIKE, 9),
];

/// Appends the SGR sequence that changes the pen from `from` to `to` (nothing when equal). When
/// an attribute has to be switched off the sequence starts from a reset and sets everything
/// `to` needs, because bold and dim share their off code.
fn write_sgr(out: &mut Vec<u8>, from: Style, to: Style) {
    if from == to {
        return;
    }
    if to.is_default() {
        out.extend_from_slice(RESET);
        return;
    }
    let mut params: Vec<u8> = Vec::with_capacity(32);
    let restart = !from.attrs.without(to.attrs).is_empty();
    let (from_fg, from_bg, from_attrs) = if restart {
        (Color::Default, Color::Default, Attrs::NONE)
    } else {
        (from.fg, from.bg, from.attrs)
    };
    if restart {
        push_decimal(&mut params, 0);
    }
    for (attr, code) in ATTR_CODES {
        if to.attrs.contains(attr) && !from_attrs.contains(attr) {
            push_param(&mut params);
            push_decimal(&mut params, code);
        }
    }
    if to.fg != from_fg {
        push_param(&mut params);
        push_color_params(&mut params, to.fg, true);
    }
    if to.bg != from_bg {
        push_param(&mut params);
        push_color_params(&mut params, to.bg, false);
    }
    out.extend_from_slice(b"\x1b[");
    out.extend_from_slice(&params);
    out.push(b'm');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::width::{grapheme_width, graphemes};

    // ---- a tiny terminal model: applies the emitted bytes the way a real terminal would ----

    struct Screen {
        cols: u16,
        rows: u16,
        cells: Vec<Cell>,
        x: u16,
        y: u16,
        pending_wrap: bool,
        pen: Style,
        cursor_visible: bool,
    }

    impl Screen {
        /// A screen full of `fill` text, as a stand-in for unknown previous content.
        fn filled(cols: u16, rows: u16, fill: &str) -> Screen {
            Screen {
                cols,
                rows,
                cells: vec![
                    Cell::new(fill, Style::new().bold());
                    usize::from(cols) * usize::from(rows)
                ],
                x: 0,
                y: 0,
                pending_wrap: false,
                pen: Style::DEFAULT,
                cursor_visible: false,
            }
        }

        fn at(&mut self, x: u16, y: u16) -> &mut Cell {
            let index = usize::from(y) * usize::from(self.cols) + usize::from(x);
            &mut self.cells[index]
        }

        fn break_pair(&mut self, x: u16, y: u16) {
            let width = self.at(x, y).width;
            if width == 0 && x > 0 {
                let style = self.at(x - 1, y).style;
                *self.at(x - 1, y) = Cell::blank(style);
            } else if width == 2 && x + 1 < self.cols {
                let style = self.at(x + 1, y).style;
                *self.at(x + 1, y) = Cell::blank(style);
            }
        }

        fn print(&mut self, text: &str) {
            for cluster in graphemes(text) {
                let width = grapheme_width(cluster) as u16;
                assert!(
                    width > 0,
                    "the emitter wrote a control or zero-width cluster {cluster:?}"
                );
                if self.pending_wrap {
                    panic!(
                        "the emitter relied on autowrap before {cluster:?} at row {}",
                        self.y
                    );
                }
                assert!(
                    self.x + width <= self.cols,
                    "wide cluster {cluster:?} does not fit"
                );
                let (x, y, pen) = (self.x, self.y, self.pen);
                self.break_pair(x, y);
                if width == 2 {
                    self.break_pair(x + 1, y);
                }
                let mut cell = Cell::new(cluster, pen);
                cell.width = width as u8;
                *self.at(x, y) = cell;
                if width == 2 {
                    *self.at(x + 1, y) = Cell::continuation(pen);
                }
                if x + width == self.cols {
                    self.x = self.cols - 1;
                    self.pending_wrap = true;
                } else {
                    self.x = x + width;
                }
            }
        }

        fn sgr(&mut self, params: &[usize]) {
            let mut i = 0;
            if params.is_empty() {
                self.pen = Style::DEFAULT;
            }
            while i < params.len() {
                let p = params[i];
                match p {
                    0 => self.pen = Style::DEFAULT,
                    1 => self.pen.attrs.insert(Attrs::BOLD),
                    2 => self.pen.attrs.insert(Attrs::DIM),
                    3 => self.pen.attrs.insert(Attrs::ITALIC),
                    4 => self.pen.attrs.insert(Attrs::UNDERLINE),
                    7 => self.pen.attrs.insert(Attrs::REVERSE),
                    9 => self.pen.attrs.insert(Attrs::STRIKE),
                    22 => self.pen.attrs.remove(Attrs::BOLD | Attrs::DIM),
                    23 => self.pen.attrs.remove(Attrs::ITALIC),
                    24 => self.pen.attrs.remove(Attrs::UNDERLINE),
                    27 => self.pen.attrs.remove(Attrs::REVERSE),
                    29 => self.pen.attrs.remove(Attrs::STRIKE),
                    30..=37 => self.pen.fg = Color::Indexed((p - 30) as u8),
                    40..=47 => self.pen.bg = Color::Indexed((p - 40) as u8),
                    90..=97 => self.pen.fg = Color::Indexed((p - 90 + 8) as u8),
                    100..=107 => self.pen.bg = Color::Indexed((p - 100 + 8) as u8),
                    39 => self.pen.fg = Color::Default,
                    49 => self.pen.bg = Color::Default,
                    38 | 48 => {
                        let color = match params.get(i + 1) {
                            Some(5) => {
                                let n = params[i + 2];
                                i += 2;
                                Color::Indexed(n as u8)
                            }
                            Some(2) => {
                                let c = Color::Rgb(
                                    params[i + 2] as u8,
                                    params[i + 3] as u8,
                                    params[i + 4] as u8,
                                );
                                i += 4;
                                c
                            }
                            other => panic!("bad extended colour {other:?}"),
                        };
                        if p == 38 {
                            self.pen.fg = color
                        } else {
                            self.pen.bg = color
                        }
                    }
                    other => panic!("unknown SGR parameter {other}"),
                }
                i += 1;
            }
        }

        fn apply(&mut self, bytes: &[u8]) {
            let text = std::str::from_utf8(bytes).expect("the emitter writes UTF-8");
            let mut rest = text;
            while !rest.is_empty() {
                if let Some(after) = rest.strip_prefix("\x1b[") {
                    let end = after
                        .find(|c: char| ('\x40'..='\x7e').contains(&c))
                        .expect("unterminated CSI");
                    let body = &after[..end];
                    let final_byte = after.as_bytes()[end];
                    self.csi(body, final_byte);
                    rest = &after[end + 1..];
                } else {
                    let end = rest.find('\x1b').unwrap_or(rest.len());
                    self.print(&rest[..end]);
                    rest = &rest[end..];
                }
            }
        }

        fn csi(&mut self, body: &str, final_byte: u8) {
            if let Some(private) = body.strip_prefix('?') {
                match (private, final_byte) {
                    ("25", b'h') => self.cursor_visible = true,
                    ("25", b'l') => self.cursor_visible = false,
                    other => panic!("unknown private mode {other:?}"),
                }
                return;
            }
            let params: Vec<usize> = if body.is_empty() {
                Vec::new()
            } else {
                body.split(';')
                    .map(|p| p.parse().expect("numeric parameter"))
                    .collect()
            };
            let first = |default: usize| match params.first() {
                Some(0) | None => default,
                Some(n) => *n,
            };
            match final_byte {
                b'm' => self.sgr(&params),
                b'H' => {
                    let row = first(1);
                    let col = match params.get(1) {
                        Some(0) | None => 1,
                        Some(n) => *n,
                    };
                    self.y = (row - 1).min(usize::from(self.rows) - 1) as u16;
                    self.x = (col - 1).min(usize::from(self.cols) - 1) as u16;
                    self.pending_wrap = false;
                }
                b'G' => {
                    self.x = (first(1) - 1).min(usize::from(self.cols) - 1) as u16;
                    self.pending_wrap = false;
                }
                b'C' => {
                    self.x =
                        (usize::from(self.x) + first(1)).min(usize::from(self.cols) - 1) as u16;
                    self.pending_wrap = false;
                }
                b'D' => {
                    self.x = usize::from(self.x).saturating_sub(first(1)) as u16;
                    self.pending_wrap = false;
                }
                b'K' => {
                    assert!(params.is_empty() || params == [0], "only EL 0 is emitted");
                    // The pending-wrap state is cleared by erasing in xterm; erase from the cursor.
                    let erase = Cell::blank(Style {
                        bg: self.pen.bg,
                        ..Style::DEFAULT
                    });
                    let (x, y) = (self.x, self.y);
                    self.break_pair(x, y);
                    for column in x..self.cols {
                        *self.at(column, y) = erase.clone();
                    }
                }
                b'J' => {
                    assert_eq!(params, [2], "only ED 2 is emitted");
                    let erase = Cell::blank(Style {
                        bg: self.pen.bg,
                        ..Style::DEFAULT
                    });
                    for cell in &mut self.cells {
                        *cell = erase.clone();
                    }
                }
                other => panic!("unknown CSI final byte {:?}", other as char),
            }
        }

        /// Cell equality as the diff defines it: the style of a continuation cell is not drawn.
        fn matches(&self, grid: &Grid) -> Result<(), String> {
            assert_eq!((self.cols, self.rows), grid.size());
            for y in 0..self.rows {
                for x in 0..self.cols {
                    let have =
                        &self.cells[usize::from(y) * usize::from(self.cols) + usize::from(x)];
                    let want = grid.cell(x, y).expect("in range");
                    let same = if want.width == 0 {
                        have.width == 0
                    } else {
                        have == want
                    };
                    if !same {
                        return Err(format!(
                            "cell ({x},{y}): terminal has {have:?}, grid wants {want:?}"
                        ));
                    }
                }
            }
            if self.cursor_visible != grid.cursor().is_some() {
                return Err(format!(
                    "cursor visible {} but grid wants {:?}",
                    self.cursor_visible,
                    grid.cursor()
                ));
            }
            if let Some((x, y)) = grid.cursor()
                && (self.x, self.y) != (x, y)
            {
                return Err(format!(
                    "cursor at ({}, {}), grid wants ({x}, {y})",
                    self.x, self.y
                ));
            }
            if !self.pen.is_default() {
                return Err(format!("pen left at {:?}", self.pen));
            }
            Ok(())
        }
    }

    // ---- fixtures ----

    const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    const TOKENS: [&str; 14] = [
        "a",
        "b",
        "Z",
        " ",
        "~",
        "\u{6F22}",
        "\u{5B57}",
        "e\u{0301}",
        "\u{1F44D}\u{1F3FD}",
        FAMILY,
        "\u{1F1EF}\u{1F1F5}",
        "\u{1F600}",
        "xyz",
        "\u{6F22}\u{5B57}\u{3042}",
    ];

    fn styles() -> [Style; 8] {
        [
            Style::DEFAULT,
            Style::new().bold(),
            Style::new().fg(Color::Indexed(1)),
            Style::new().bg(Color::Indexed(4)),
            Style::new()
                .fg(Color::Rgb(10, 200, 30))
                .bg(Color::Indexed(200)),
            Style::new().reverse().italic(),
            Style::new().fg(Color::Indexed(12)).dim().underline(),
            Style::new().bold().strike().bg(Color::Rgb(1, 2, 3)),
        ]
    }

    fn scribble(rng: &mut Rng, grid: &mut Grid, strokes: usize) {
        let palette = styles();
        for _ in 0..strokes {
            let x = rng.below(usize::from(grid.cols()) + 1) as u16;
            let y = rng.below(usize::from(grid.rows())) as u16;
            let style = palette[rng.below(palette.len())];
            if rng.below(6) == 0 {
                let (w, h) = (rng.below(8) as u16, 1 + rng.below(3) as u16);
                grid.fill(x, y, w, h, style);
            } else {
                let mut text = String::new();
                for _ in 0..1 + rng.below(5) {
                    text.push_str(TOKENS[rng.below(TOKENS.len())]);
                }
                grid.put(x, y, &text, style);
            }
        }
        if rng.below(3) == 0 {
            let cursor = (
                rng.below(usize::from(grid.cols())) as u16,
                rng.below(usize::from(grid.rows())) as u16,
            );
            grid.set_cursor(Some(cursor));
        }
    }

    fn emitted(prev: &Grid, next: &Grid) -> Vec<u8> {
        let mut out = Vec::new();
        diff(prev, next, &mut out);
        out
    }

    fn check(screen: &mut Screen, bytes: &[u8], grid: &Grid, what: &str) {
        screen.apply(bytes);
        if let Err(message) = screen.matches(grid) {
            panic!(
                "{what}: {message}\nbytes: {:?}",
                String::from_utf8_lossy(bytes)
            );
        }
    }

    // ---- pinned byte sequences ----

    #[test]
    fn empty_grids_do_not_panic() {
        for (cols, rows) in [(0, 0), (0, 4), (4, 0), (1, 1)] {
            let blank = Grid::new(cols, rows);
            assert!(emitted(&blank, &blank.clone()).is_empty());
            let mut out = Vec::new();
            full(&blank, &mut out);
            assert!(out.starts_with(b"\x1b[0m"));
            let mut other = Grid::new(cols + 1, rows + 1);
            other.put(0, 0, "x", Style::DEFAULT);
            assert!(!emitted(&blank, &other).is_empty());
        }
        // A wide cluster cannot be written into a one-column grid.
        let mut one = Grid::new(1, 1);
        assert_eq!(one.put(0, 0, "\u{6F22}", Style::DEFAULT), 0);
        assert!(emitted(&Grid::new(1, 1), &one).is_empty());
    }

    #[test]
    fn identical_grids_emit_nothing() {
        let mut a = Grid::new(10, 3);
        a.put(1, 1, "hello", Style::new().bold());
        assert!(emitted(&a, &a.clone()).is_empty());
        a.set_cursor(Some((2, 2)));
        assert!(emitted(&a, &a.clone()).is_empty());
    }

    #[test]
    fn one_changed_cell_is_one_move_and_one_character() {
        let prev = Grid::new(10, 4);
        let mut next = prev.clone();
        next.put(4, 2, "b", Style::DEFAULT);
        assert_eq!(emitted(&prev, &next), b"\x1b[3;5Hb");
    }

    #[test]
    fn first_cell_uses_the_short_home_forms() {
        let prev = Grid::new(10, 4);
        let mut next = prev.clone();
        next.put(0, 0, "xy", Style::DEFAULT);
        assert_eq!(emitted(&prev, &next), b"\x1b[Hxy");
        let mut next = prev.clone();
        next.put(0, 3, "x", Style::DEFAULT);
        assert_eq!(emitted(&prev, &next), b"\x1b[4Hx");
    }

    #[test]
    fn style_changes_are_incremental_and_the_pen_is_reset_at_the_end() {
        let prev = Grid::new(10, 1);
        let mut next = prev.clone();
        next.put(0, 0, "x", Style::new().bold());
        assert_eq!(emitted(&prev, &next), b"\x1b[H\x1b[1mx\x1b[0m");
        let mut next = prev.clone();
        next.put(0, 0, "a", Style::new().bold());
        next.put(1, 0, "b", Style::new().bold().fg(Color::Indexed(1)));
        next.put(
            2,
            0,
            "c",
            Style::new()
                .bold()
                .fg(Color::Indexed(9))
                .bg(Color::Indexed(200)),
        );
        assert_eq!(
            emitted(&prev, &next),
            b"\x1b[H\x1b[1ma\x1b[31mb\x1b[91;48;5;200mc\x1b[0m".to_vec()
        );
    }

    #[test]
    fn removing_an_attribute_restarts_from_a_reset() {
        let prev = Grid::new(10, 1);
        let mut next = prev.clone();
        next.put(0, 0, "a", Style::new().bold().dim());
        next.put(1, 0, "b", Style::new().dim());
        assert_eq!(emitted(&prev, &next), b"\x1b[H\x1b[1;2ma\x1b[0;2mb\x1b[0m");
    }

    #[test]
    fn rgb_is_written_in_true_colour_and_reduced_for_shallower_terminals() {
        let prev = Grid::new(4, 1);
        let mut next = prev.clone();
        next.put(
            0,
            0,
            "x",
            Style::new()
                .fg(Color::Rgb(255, 0, 0))
                .bg(Color::Rgb(0, 0, 0)),
        );
        assert_eq!(
            emitted(&prev, &next),
            b"\x1b[H\x1b[38;2;255;0;0;48;2;0;0;0mx\x1b[0m"
        );
        let mut out = Vec::new();
        diff_with(
            &prev,
            &next,
            &mut out,
            &DiffOptions {
                color: ColorDepth::Ansi256,
            },
        );
        assert_eq!(out, b"\x1b[H\x1b[38;5;196;48;5;16mx\x1b[0m");
        let mut out = Vec::new();
        diff_with(
            &prev,
            &next,
            &mut out,
            &DiffOptions {
                color: ColorDepth::Ansi16,
            },
        );
        assert_eq!(out, b"\x1b[H\x1b[91;40mx\x1b[0m");
    }

    #[test]
    fn a_blank_tail_is_erased_with_el_under_the_default_pen() {
        let mut prev = Grid::new(30, 2);
        prev.put(
            0,
            0,
            "abcdefghijklmnopqrstuvwxyz",
            Style::new().bg(Color::Indexed(4)),
        );
        let next = Grid::new(30, 2);
        assert_eq!(emitted(&prev, &next), b"\x1b[H\x1b[K");
        // Partial: the first three characters stay, the rest of the row is erased.
        let mut next = Grid::new(30, 2);
        next.put(0, 0, "abc", Style::new().bg(Color::Indexed(4)));
        assert_eq!(emitted(&prev, &next), b"\x1b[1;4H\x1b[K");
    }

    #[test]
    fn a_short_tail_is_written_not_erased() {
        let mut prev = Grid::new(10, 1);
        prev.put(0, 0, "abc", Style::DEFAULT);
        let next = Grid::new(10, 1);
        assert_eq!(emitted(&prev, &next), b"\x1b[H   ");
    }

    #[test]
    fn unchanged_cells_between_changes_are_rewritten_when_cheaper_than_a_move() {
        let mut prev = Grid::new(20, 1);
        prev.put(0, 0, "a.b", Style::DEFAULT);
        let mut next = prev.clone();
        next.put(0, 0, "X.Y", Style::DEFAULT);
        // "X", then one unchanged cell (1 byte) beats a 3-byte move, then "Y".
        assert_eq!(emitted(&prev, &next), b"\x1b[HX.Y");
        // A gap of 6 cells costs more than a CUF of 6 (4 bytes): moved over.
        let mut prev = Grid::new(20, 1);
        prev.put(0, 0, "a......b", Style::DEFAULT);
        let mut next = prev.clone();
        next.put(0, 0, "X......Y", Style::DEFAULT);
        assert_eq!(emitted(&prev, &next), b"\x1b[HX\x1b[6CY");
    }

    #[test]
    fn a_wide_cluster_is_written_once_at_its_first_cell() {
        let prev = Grid::new(10, 1);
        let mut next = prev.clone();
        next.put(2, 0, "\u{6F22}", Style::DEFAULT);
        assert_eq!(emitted(&prev, &next), "\x1b[1;3H\u{6F22}".as_bytes());
        // Both cells of an unchanged wide cluster are skipped.
        let prev = next.clone();
        let mut next = prev.clone();
        next.put(5, 0, "z", Style::DEFAULT);
        assert_eq!(emitted(&prev, &next), b"\x1b[1;6Hz");
    }

    #[test]
    fn the_last_column_leaves_the_cursor_unknown() {
        let prev = Grid::new(4, 2);
        let mut next = prev.clone();
        next.put(3, 0, "a", Style::DEFAULT);
        next.put(0, 1, "b", Style::DEFAULT);
        // After the write in column 4 the next write needs an absolute move: row 2, column 1 is
        // "ESC [ 2 H".
        assert_eq!(emitted(&prev, &next), b"\x1b[1;4Ha\x1b[2Hb");
    }

    #[test]
    fn a_multi_codepoint_wide_cluster_forces_an_absolute_move() {
        let prev = Grid::new(10, 1);
        let mut next = prev.clone();
        next.put(0, 0, FAMILY, Style::DEFAULT);
        next.put(2, 0, "x", Style::DEFAULT);
        assert_eq!(
            emitted(&prev, &next),
            format!("\x1b[H{FAMILY}\x1b[1;3Hx").as_bytes()
        );
    }

    #[test]
    fn cursor_is_hidden_while_writing_and_shown_at_its_position() {
        let mut prev = Grid::new(10, 3);
        prev.set_cursor(Some((0, 0)));
        let mut next = prev.clone();
        next.put(1, 0, "q", Style::DEFAULT);
        next.set_cursor(Some((2, 1)));
        assert_eq!(
            emitted(&prev, &next),
            b"\x1b[?25l\x1b[1;2Hq\x1b[2;3H\x1b[?25h"
        );
    }

    #[test]
    fn cursor_only_changes_emit_only_cursor_bytes() {
        let prev = Grid::new(10, 3);
        let mut next = prev.clone();
        next.set_cursor(Some((2, 1)));
        assert_eq!(emitted(&prev, &next), b"\x1b[2;3H\x1b[?25h");
        let mut moved = next.clone();
        moved.set_cursor(Some((5, 1)));
        assert_eq!(emitted(&next, &moved), b"\x1b[2;6H");
        assert_eq!(emitted(&moved, &prev), b"\x1b[?25l");
    }

    #[test]
    fn size_change_is_a_full_repaint() {
        let prev = Grid::new(4, 2);
        let mut next = Grid::new(5, 2);
        next.put(0, 0, "hi", Style::DEFAULT);
        let bytes = emitted(&prev, &next);
        assert!(bytes.starts_with(b"\x1b[0m\x1b[?25l\x1b[H\x1b[2J"));
        let mut screen = Screen::filled(5, 2, "#");
        check(&mut screen, &bytes, &next, "resize");
    }

    #[test]
    fn full_erases_unknown_content_and_draws_every_cell() {
        let mut next = Grid::new(12, 3);
        next.put(0, 0, "title", Style::new().bold());
        next.put(3, 2, "\u{6F22}\u{5B57}", Style::new().bg(Color::Indexed(2)));
        next.fill(8, 1, 3, 1, Style::new().bg(Color::Indexed(1)));
        next.set_cursor(Some((4, 1)));
        let mut out = Vec::new();
        full(&next, &mut out);
        let mut screen = Screen::filled(12, 3, "#");
        check(&mut screen, &out, &next, "full");
    }

    #[test]
    fn full_of_a_blank_grid_is_only_the_erase() {
        let mut out = Vec::new();
        full(&Grid::new(6, 2), &mut out);
        assert_eq!(out, b"\x1b[0m\x1b[?25l\x1b[H\x1b[2J");
    }

    #[test]
    fn full_with_a_cell_in_the_last_corner_does_not_scroll() {
        let mut next = Grid::new(5, 3);
        next.put(4, 2, "z", Style::DEFAULT);
        next.put(0, 0, "a", Style::DEFAULT);
        let mut out = Vec::new();
        full(&next, &mut out);
        let mut screen = Screen::filled(5, 3, "#");
        check(&mut screen, &out, &next, "corner");
    }

    // ---- model-checked behaviour ----

    #[test]
    fn overwriting_wide_clusters_with_narrow_text_and_back() {
        let styled = Style::new().fg(Color::Indexed(5));
        let mut a = Grid::new(10, 2);
        a.put(0, 0, "\u{6F22}\u{5B57}\u{3042}x", styled);
        a.put(0, 1, "abcdefgh", Style::DEFAULT);
        let mut b = Grid::new(10, 2);
        b.put(0, 0, "ab", styled);
        b.put(2, 0, "\u{6F22}", styled);
        b.put(0, 1, "a\u{6F22}\u{5B57}e", Style::DEFAULT);
        let c = Grid::new(10, 2);
        let mut screen = Screen::filled(10, 2, "#");
        let mut out = Vec::new();
        full(&a, &mut out);
        check(&mut screen, &out, &a, "a");
        for (from, to, name) in [
            (&a, &b, "a to b"),
            (&b, &a, "b to a"),
            (&a, &c, "a to c"),
            (&c, &b, "c to b"),
        ] {
            check(&mut screen, &emitted(from, to), to, name);
        }
    }

    #[test]
    fn styled_blanks_and_background_runs() {
        let blue = Style::new().bg(Color::Indexed(4));
        let mut a = Grid::new(40, 3);
        a.fill(0, 0, 40, 1, blue);
        a.put(2, 0, "status", blue.bold());
        a.fill(5, 2, 20, 1, Style::new().reverse());
        let mut b = Grid::new(40, 3);
        b.fill(0, 0, 10, 1, blue);
        b.put(2, 0, "status", blue.bold());
        let mut screen = Screen::filled(40, 3, "#");
        let mut out = Vec::new();
        full(&a, &mut out);
        check(&mut screen, &out, &a, "a");
        check(&mut screen, &emitted(&a, &b), &b, "a to b");
        check(&mut screen, &emitted(&b, &a), &a, "b to a");
    }

    /// The final bytes of every CSI sequence in `bytes`.
    fn csi_finals(bytes: &[u8]) -> Vec<u8> {
        let mut finals = Vec::new();
        let mut i = 0;
        while i + 1 < bytes.len() {
            if bytes[i] == 0x1b && bytes[i + 1] == b'[' {
                i += 2;
                while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() {
                    finals.push(bytes[i]);
                }
            }
            i += 1;
        }
        finals
    }

    #[test]
    fn random_frames_cover_every_kind_of_sequence() {
        let mut seen = std::collections::BTreeSet::new();
        let mut total = 0usize;
        for seed in 1..=60u64 {
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (seed * 0x1234_5679));
            let cols = 1 + rng.below(40) as u16;
            let rows = 1 + rng.below(6) as u16;
            let mut current = Grid::new(cols, rows);
            for _ in 0..12 {
                let mut next = if rng.below(4) == 0 {
                    Grid::new(cols, rows)
                } else {
                    current.clone()
                };
                let strokes = 1 + rng.below(5);
                scribble(&mut rng, &mut next, strokes);
                let bytes = emitted(&current, &next);
                total += bytes.len();
                seen.extend(csi_finals(&bytes));
                if bytes.iter().any(|&b| b >= 0x80) {
                    seen.insert(b'W');
                }
                current = next;
            }
        }
        for needed in *b"HmKChlW" {
            assert!(
                seen.contains(&needed),
                "no frame produced {:?}",
                needed as char
            );
        }
        assert!(
            total > 5000,
            "only {total} bytes emitted by the random frames"
        );
    }

    #[test]
    fn full_screen_frames_are_cheap_to_diff() {
        // A 200 x 50 screen of mixed text, one line changing between frames: the cost of a diff
        // is the cost of comparing 10,000 cells. Printed for the record; the bound is loose
        // because this runs unoptimised on a busy machine.
        let (cols, rows) = (200u16, 50u16);
        let mut a = Grid::new(cols, rows);
        let palette = styles();
        for y in 0..rows {
            let line = format!("line {y:03} {}", "lorem ipsum dolor sit amet ".repeat(7));
            a.put(0, y, &line, palette[usize::from(y) % palette.len()]);
        }
        let mut b = a.clone();
        b.put(10, 20, "CHANGED", Style::new().bold());
        let mut out = Vec::new();
        let started = std::time::Instant::now();
        let rounds = 50u32;
        for round in 0..rounds {
            out.clear();
            if round % 2 == 0 {
                diff(&a, &b, &mut out);
            } else {
                diff(&b, &a, &mut out);
            }
        }
        let per_frame = started.elapsed() / rounds;
        eprintln!(
            "diff 200x50, one changed line: {per_frame:?} per frame, {} bytes",
            out.len()
        );
        assert!(!out.is_empty() && out.len() < 64, "{} bytes", out.len());
        assert!(
            per_frame < std::time::Duration::from_millis(100),
            "{per_frame:?} per frame"
        );
        let mut full_out = Vec::new();
        let started = std::time::Instant::now();
        full(&a, &mut full_out);
        eprintln!(
            "full 200x50: {:?}, {} bytes",
            started.elapsed(),
            full_out.len()
        );
    }

    #[test]
    fn random_frames_converge_to_the_target_grid() {
        for seed in 1..=60u64 {
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (seed * 0x1234_5679));
            let cols = 1 + rng.below(40) as u16;
            let rows = 1 + rng.below(6) as u16;
            let mut screen = Screen::filled(cols, rows, "#");
            let mut current = Grid::new(cols, rows);
            let mut out = Vec::new();
            scribble(&mut rng, &mut current, 6);
            full(&current, &mut out);
            check(&mut screen, &out, &current, &format!("seed {seed} full"));
            for frame in 0..12 {
                let mut next = if rng.below(4) == 0 {
                    Grid::new(cols, rows)
                } else {
                    current.clone()
                };
                let strokes = 1 + rng.below(5);
                scribble(&mut rng, &mut next, strokes);
                if rng.below(5) == 0 {
                    next.set_cursor(None);
                }
                let bytes = emitted(&current, &next);
                check(
                    &mut screen,
                    &bytes,
                    &next,
                    &format!("seed {seed} frame {frame} ({cols}x{rows})"),
                );
                if current == next {
                    assert!(
                        bytes.is_empty(),
                        "seed {seed}: equal grids emitted {bytes:?}"
                    );
                }
                current = next;
            }
        }
    }

    #[test]
    fn shallow_colour_depths_never_emit_deeper_sequences() {
        let mut rng = Rng(42);
        let mut grid = Grid::new(30, 4);
        scribble(&mut rng, &mut grid, 30);
        for (depth, banned) in [
            (ColorDepth::Ansi16, "38;5;"),
            (ColorDepth::Ansi256, "38;2;"),
        ] {
            let mut out = Vec::new();
            full_with(&grid, &mut out, &DiffOptions { color: depth });
            let text = String::from_utf8_lossy(&out).to_string();
            assert!(!text.contains(banned), "{depth:?} emitted {banned}");
            assert!(
                !text.contains("48;2;"),
                "{depth:?} emitted a true colour background"
            );
            if depth == ColorDepth::Ansi16 {
                assert!(!text.contains("48;5;"));
            }
            let mut screen = Screen::filled(30, 4, "#");
            screen.apply(&out);
            assert!(screen.pen.is_default());
        }
    }

    #[test]
    fn output_never_contains_control_bytes_except_escape_sequences() {
        let mut rng = Rng(7);
        let mut grid = Grid::new(30, 5);
        scribble(&mut rng, &mut grid, 40);
        grid.put(0, 0, "tab\there\nnew\u{1b}[31mred\u{7}bell", Style::DEFAULT);
        let mut out = Vec::new();
        full(&grid, &mut out);
        let mut i = 0;
        while i < out.len() {
            if out[i] == 0x1b {
                assert_eq!(out[i + 1], b'[', "only CSI sequences are emitted");
                i += 2;
                while !(0x40..=0x7e).contains(&out[i]) {
                    i += 1;
                }
            } else {
                assert!(
                    out[i] >= 0x20 && out[i] != 0x7f,
                    "control byte {:#x} at {i}",
                    out[i]
                );
            }
            i += 1;
        }
    }
}
