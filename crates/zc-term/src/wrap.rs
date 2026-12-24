//! Styled text: spans, lines, wrapping and truncation.
//!
//! The unit of work is the extended grapheme cluster (see `width.rs`): a cluster is never split
//! between two rows, and its width is the width the grid will give it. Wrapping is greedy.
//!
//! * [`WrapMode::Word`] breaks after whitespace; a word wider than the row is broken by cluster.
//!   East Asian wide clusters are break opportunities on both sides (CJK text has no spaces),
//!   except before closing punctuation. Whitespace that does not fit hangs at the end of its row
//!   and is trimmed when the row is built ([`WrapOptions::trim_wrapped`]).
//! * [`WrapMode::WordOrMark`] breaks after marks like `-` and `/` too and keeps every blank: the
//!   rows of the terminal library the ported views were made for.
//! * [`WrapMode::Char`] breaks wherever the row is full (code, paths, URLs).
//! * [`WrapMode::NoWrap`] only honours hard breaks (`\n`); rows longer than the box are clipped
//!   by the painter.
//!
//! Tabs expand to the next tab stop, measured from the start of the row. Control characters other
//! than tab and newline are dropped: they must never reach the grid. A lone cluster wider than the
//! row is placed anyway, so every call makes progress.

use std::borrow::Cow;
use std::ops::{Range, RangeInclusive};

use crate::cell::Style;
use crate::width::{grapheme_indices, grapheme_width, graphemes, str_width};

/// The one-column ellipsis appended by the truncation functions.
pub const ELLIPSIS: &str = "\u{2026}";

/// A run of text in one style.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// The text. It may contain `\n` (a hard break) and `\t`.
    pub text: String,
    /// The style of every cluster of `text`.
    pub style: Style,
}

impl Span {
    /// A span of `text` in `style`.
    pub fn new(text: impl Into<String>, style: Style) -> Span {
        Span {
            text: text.into(),
            style,
        }
    }

    /// A span in the default style.
    pub fn plain(text: impl Into<String>) -> Span {
        Span {
            text: text.into(),
            style: Style::default(),
        }
    }

    /// Columns the text occupies when tabs and newlines are ignored (they count 0).
    pub fn width(&self) -> usize {
        str_width(&self.text)
    }
}

/// What a rendered line stands for. Wrapped continuation rows keep the metadata of their origin.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LineMeta {
    /// Ordinary text.
    #[default]
    Text,
    /// A heading of the given level (1 to 6).
    Heading(u8),
    /// A line inside a block quote.
    Quote,
    /// A line of a code block; `lang` is the info string of the fence, kept for a highlighter.
    Code {
        /// Language named on the opening fence, if any.
        lang: Option<String>,
    },
    /// A thematic break.
    Rule,
    /// A row of a table.
    Table,
}

/// One row of styled text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// The styled runs of the row, left to right.
    pub spans: Vec<Span>,
    /// What the row stands for.
    pub meta: LineMeta,
}

impl Line {
    /// A line of ordinary text.
    pub fn new(spans: Vec<Span>) -> Line {
        Line {
            spans,
            meta: LineMeta::Text,
        }
    }

    /// A line with metadata.
    pub fn with_meta(spans: Vec<Span>, meta: LineMeta) -> Line {
        Line { spans, meta }
    }

    /// A line of one span.
    pub fn plain(text: impl Into<String>, style: Style) -> Line {
        Line::new(vec![Span::new(text, style)])
    }

    /// A line without text.
    pub fn empty() -> Line {
        Line::default()
    }

    /// Columns of the line (tabs count 0: wrapped output contains no tabs).
    pub fn width(&self) -> usize {
        self.spans.iter().map(Span::width).sum()
    }

    /// The text of the line without styles.
    pub fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }

    /// True when the line has no visible text.
    pub fn is_blank(&self) -> bool {
        self.spans
            .iter()
            .all(|span| span.text.chars().all(char::is_whitespace))
    }
}

/// Where a row may break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrapMode {
    /// After whitespace; over-long words by cluster.
    Word,
    /// After a blank, a mark such as `-`, `/`, `.` or a bracket, or a character of a script that
    /// is written without blanks. A blank takes its place in the row like any other character. A
    /// part that is wider than the row is cut, and from there on every row up to the next hard
    /// break is filled to its end.
    WordOrMark,
    /// Wherever the row is full.
    Char,
    /// Never (hard breaks only).
    NoWrap,
}

/// Options of [`wrap_with`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrapOptions {
    /// Where rows may break.
    pub mode: WrapMode,
    /// Distance between tab stops (0 is treated as 1).
    pub tab_width: usize,
    /// Drop the whitespace at the end of a row that ended by wrapping.
    pub trim_wrapped: bool,
}

impl Default for WrapOptions {
    fn default() -> Self {
        WrapOptions {
            mode: WrapMode::Word,
            tab_width: 4,
            trim_wrapped: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Word,
    Wide,
    Space,
    Tab,
    Newline,
}

#[derive(Clone, Copy, Debug)]
struct Atom {
    span: usize,
    start: usize,
    end: usize,
    cols: usize,
    class: Class,
    /// A wide cluster that must not start a row (closing punctuation).
    no_break_before: bool,
    /// Decides where a row of [`WrapMode::WordOrMark`] may end.
    script: Script,
}

#[derive(Clone, Copy, Debug)]
struct Row {
    first: usize,
    last: usize,
    soft: bool,
}

const CLOSING_PUNCTUATION: &str = "\u{ff0c}\u{3002}\u{3001}\u{ff1b}\u{ff1a}\u{ff01}\u{ff1f}\u{ff09}\u{300d}\u{300f}\u{3011}\u{300b}\u{3009}\u{2026}\u{30fc}";

fn classify(cluster: &str) -> Option<(Class, usize, bool)> {
    match cluster {
        "\n" | "\r\n" => return Some((Class::Newline, 0, false)),
        "\t" => return Some((Class::Tab, 0, false)),
        _ => {}
    }
    let first = cluster.chars().next()?;
    if first.is_control() {
        return None;
    }
    let cols = grapheme_width(cluster);
    if first != '\u{a0}' && cluster.chars().all(char::is_whitespace) {
        return Some((Class::Space, cols, false));
    }
    if cols >= 2 {
        return Some((Class::Wide, cols, CLOSING_PUNCTUATION.contains(cluster)));
    }
    Some((Class::Word, cols, false))
}

/// The characters after which [`WrapMode::WordOrMark`] may end a row: blanks (the one that is
/// called "no-break space" too) and marks.
const MARKS: [RangeInclusive<char>; 18] = [
    ' '..='!',
    '('..=')',
    ','..='/',
    ':'..=';',
    '?'..='?',
    '['..=']',
    '{'..='{',
    '}'..='}',
    '\u{a0}'..='\u{a0}',
    '\u{ad}'..='\u{ad}',
    '\u{1680}'..='\u{1680}',
    '\u{2000}'..='\u{200b}',
    '\u{2010}'..='\u{2010}',
    '\u{202f}'..='\u{202f}',
    '\u{205f}'..='\u{205f}',
    '\u{3000}'..='\u{3002}',
    '\u{ff01}'..='\u{ff01}',
    '\u{ff1f}'..='\u{ff1f}',
];

/// The scripts that are written without blanks. [`WrapMode::WordOrMark`] may end a row where one
/// of their characters and an ASCII letter, digit or `_` meet, not between two of them.
const SCRIPTS_WITHOUT_BLANKS: [RangeInclusive<char>; 11] = [
    '\u{1100}'..='\u{11ff}',
    '\u{3040}'..='\u{3098}',
    '\u{309b}'..='\u{30ff}',
    '\u{3130}'..='\u{318f}',
    '\u{31f0}'..='\u{31ff}',
    '\u{3400}'..='\u{4dbf}',
    '\u{4e00}'..='\u{9fff}',
    '\u{a960}'..='\u{a97f}',
    '\u{ac00}'..='\u{d7ff}',
    '\u{f900}'..='\u{faff}',
    '\u{ff66}'..='\u{ff9d}',
];

/// What [`WrapMode::WordOrMark`] tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    /// A row may end after it.
    Mark,
    /// An ASCII letter, a digit or `_`.
    Ascii,
    /// One of [`SCRIPTS_WITHOUT_BLANKS`].
    WithoutBlanks,
    /// Any other character.
    Other,
}

fn script_of(c: char) -> Script {
    let within = |ranges: &[RangeInclusive<char>]| ranges.iter().any(|range| range.contains(&c));
    if c == '\t' || within(&MARKS) {
        Script::Mark
    } else if c.is_ascii_alphanumeric() || c == '_' {
        Script::Ascii
    } else if within(&SCRIPTS_WITHOUT_BLANKS) {
        Script::WithoutBlanks
    } else {
        Script::Other
    }
}

/// Whether a row of [`WrapMode::WordOrMark`] may end between two neighbours.
fn may_part(before: Script, after: Script) -> bool {
    matches!(
        (before, after),
        (Script::Mark, _)
            | (Script::Ascii, Script::WithoutBlanks)
            | (Script::WithoutBlanks, Script::Ascii)
    )
}

fn push_atoms(text: &str, span: usize, out: &mut Vec<Atom>) {
    for (offset, cluster) in grapheme_indices(text) {
        if let Some((class, cols, no_break_before)) = classify(cluster) {
            out.push(Atom {
                span,
                start: offset,
                end: offset + cluster.len(),
                cols,
                class,
                no_break_before,
                script: cluster.chars().next().map_or(Script::Other, script_of),
            });
        }
    }
}

fn atoms_of(spans: &[Span]) -> Vec<Atom> {
    let mut atoms = Vec::new();
    for (index, span) in spans.iter().enumerate() {
        push_atoms(&span.text, index, &mut atoms);
    }
    atoms
}

fn tab_advance(col: usize, tab_width: usize) -> usize {
    let stop = tab_width.max(1);
    stop - col % stop
}

/// The columns of a tab at `col`: up to the next stop, or its own number (see [`fix_tabs`]).
fn tab_cols(tab: &Atom, col: usize, tab_width: usize) -> usize {
    match tab.cols {
        0 => tab_advance(col, tab_width),
        fixed => fixed,
    }
}

/// Every tab takes `cols` columns, wherever it stands.
fn fix_tabs(atoms: &mut [Atom], cols: usize) {
    let tabs = atoms.iter_mut().filter(|atom| atom.class == Class::Tab);
    tabs.for_each(|tab| tab.cols = cols);
}

/// [`flow`] for [`WrapMode::WordOrMark`].
fn flow_to_marks(atoms: &[Atom], width: usize, tab_width: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut first = 0;
    let mut col = 0;
    // Where the row may end last, and whether a part of this line was cut.
    let mut end: Option<usize> = None;
    let mut cut = false;
    let mut i = 0;
    while i < atoms.len() {
        let atom = atoms[i];
        if atom.class == Class::Newline {
            rows.push(Row {
                first,
                last: i,
                soft: false,
            });
            i += 1;
            (first, col, end, cut) = (i, 0, None, false);
            continue;
        }
        if i > first && may_part(atoms[i - 1].script, atom.script) {
            end = Some(i);
        }
        let cols = match atom.class {
            Class::Tab => tab_cols(&atom, col, tab_width),
            _ => atom.cols,
        };
        if col + cols > width && i > first {
            let last = end.filter(|_| !cut).unwrap_or(i);
            cut |= end.is_none();
            rows.push(Row {
                first,
                last,
                soft: true,
            });
            i = last;
            (first, col, end) = (i, 0, None);
            continue;
        }
        col += cols;
        i += 1;
    }
    rows.push(Row {
        first,
        last: atoms.len(),
        soft: false,
    });
    rows
}

/// Splits the atoms into rows. A row is the atom range `first..last`; newline atoms are not part
/// of any row. The rows always cover every non-newline atom, in order.
fn flow(atoms: &[Atom], width: usize, mode: WrapMode, tab_width: usize) -> Vec<Row> {
    let width = width.max(1);
    if mode == WrapMode::WordOrMark {
        return flow_to_marks(atoms, width, tab_width);
    }
    let mut rows = Vec::new();
    let mut i = 0;
    let mut row_start = 0;
    let mut col = 0usize;
    let mut brk: Option<usize> = None;
    while i < atoms.len() {
        let atom = atoms[i];
        match atom.class {
            Class::Newline => {
                rows.push(Row {
                    first: row_start,
                    last: i,
                    soft: false,
                });
                i += 1;
                row_start = i;
                col = 0;
                brk = None;
                continue;
            }
            Class::Space | Class::Tab => {
                let cols = if atom.class == Class::Tab {
                    tab_cols(&atom, col, tab_width)
                } else {
                    atom.cols
                };
                if mode == WrapMode::Char && col + cols > width && col > 0 {
                    rows.push(Row {
                        first: row_start,
                        last: i,
                        soft: true,
                    });
                    row_start = i;
                    col = 0;
                    continue;
                }
                if mode == WrapMode::NoWrap || col + cols <= width {
                    col += cols;
                }
                if mode == WrapMode::Word {
                    brk = Some(i + 1);
                }
                i += 1;
                continue;
            }
            Class::Word | Class::Wide => {}
        }
        if mode == WrapMode::NoWrap {
            col += atom.cols;
            i += 1;
            continue;
        }
        if atom.class == Class::Wide
            && mode == WrapMode::Word
            && !atom.no_break_before
            && i > row_start
        {
            brk = Some(i);
        }
        if col + atom.cols > width && col > 0 {
            let split = match mode {
                WrapMode::Word => brk.filter(|&b| b > row_start && b <= i).unwrap_or(i),
                _ => i,
            };
            rows.push(Row {
                first: row_start,
                last: split,
                soft: true,
            });
            row_start = split;
            i = split;
            col = 0;
            brk = None;
            continue;
        }
        col += atom.cols;
        if atom.class == Class::Wide
            && mode == WrapMode::Word
            && !atoms.get(i + 1).is_some_and(|next| next.no_break_before)
        {
            brk = Some(i + 1);
        }
        i += 1;
    }
    rows.push(Row {
        first: row_start,
        last: atoms.len(),
        soft: false,
    });
    rows
}

fn build_row(
    spans: &[Span],
    atoms: &[Atom],
    row: Row,
    width: usize,
    opts: &WrapOptions,
) -> Vec<Span> {
    let mut end = row.last;
    if row.soft && opts.trim_wrapped && opts.mode != WrapMode::WordOrMark {
        while end > row.first && matches!(atoms[end - 1].class, Class::Space | Class::Tab) {
            end -= 1;
        }
    }
    let mut out: Vec<Span> = Vec::new();
    let mut current: Option<usize> = None;
    let mut col = 0usize;
    for atom in &atoms[row.first..end] {
        // Same rule as `flow`: whitespace that does not fit the row hangs past the edge. It takes
        // no columns and is not emitted, so a row is never wider than the width.
        let hangs = |cols: usize, col: usize| {
            matches!(atom.class, Class::Space | Class::Tab)
                && opts.mode != WrapMode::NoWrap
                && col + cols > width.max(1)
        };
        let text: Cow<str> = if atom.class == Class::Tab {
            let advance = tab_cols(atom, col, opts.tab_width);
            if hangs(advance, col) {
                continue;
            }
            col += advance;
            Cow::Owned(" ".repeat(advance))
        } else {
            if hangs(atom.cols, col) {
                continue;
            }
            col += atom.cols;
            Cow::Borrowed(&spans[atom.span].text[atom.start..atom.end])
        };
        match (current, out.last_mut()) {
            (Some(index), Some(last)) if index == atom.span => last.text.push_str(&text),
            _ => {
                out.push(Span {
                    text: text.into_owned(),
                    style: spans[atom.span].style,
                });
                current = Some(atom.span);
            }
        }
    }
    out
}

/// Wraps `spans` into rows of at most `width` columns with the default options (word wrap, tab
/// stops every 4 columns). Styles are preserved, `\n` is a hard break, and the result always has
/// at least one row.
pub fn wrap(spans: &[Span], width: usize) -> Vec<Line> {
    wrap_with(spans, width, &WrapOptions::default())
}

/// [`wrap`] with explicit options.
pub fn wrap_with(spans: &[Span], width: usize, opts: &WrapOptions) -> Vec<Line> {
    wrap_atoms(spans, &atoms_of(spans), width, opts)
}

/// [`wrap_with`] where every tab takes `opts.tab_width` columns, wherever it stands, instead of
/// reaching to the next stop.
pub fn wrap_with_fixed_tabs(spans: &[Span], width: usize, opts: &WrapOptions) -> Vec<Line> {
    let mut atoms = atoms_of(spans);
    fix_tabs(&mut atoms, opts.tab_width);
    wrap_atoms(spans, &atoms, width, opts)
}

fn wrap_atoms(spans: &[Span], atoms: &[Atom], width: usize, opts: &WrapOptions) -> Vec<Line> {
    flow(atoms, width, opts.mode, opts.tab_width)
        .into_iter()
        .map(|row| Line::new(build_row(spans, atoms, row, width, opts)))
        .collect()
}

/// Wraps one line; every row keeps the metadata of `line`.
pub fn wrap_line(line: &Line, width: usize, opts: &WrapOptions) -> Vec<Line> {
    with_meta(wrap_with(&line.spans, width, opts), line)
}

/// [`wrap_line`] by [`wrap_with_fixed_tabs`].
pub fn wrap_line_with_fixed_tabs(line: &Line, width: usize, opts: &WrapOptions) -> Vec<Line> {
    with_meta(wrap_with_fixed_tabs(&line.spans, width, opts), line)
}

fn with_meta(mut rows: Vec<Line>, line: &Line) -> Vec<Line> {
    for row in &mut rows {
        row.meta = line.meta.clone();
    }
    rows
}

/// Wraps every line separately (the lines are hard breaks of each other).
pub fn wrap_lines(lines: &[Line], width: usize, opts: &WrapOptions) -> Vec<Line> {
    lines
        .iter()
        .flat_map(|line| wrap_line(line, width, opts))
        .collect()
}

/// Wraps plain text into strings (word wrap, default options).
pub fn wrap_plain(text: &str, width: usize) -> Vec<String> {
    wrap(&[Span::plain(text)], width)
        .iter()
        .map(Line::text)
        .collect()
}

/// The widest unwrapped row of `spans` in columns (hard breaks split rows, tabs expand).
pub fn natural_width(spans: &[Span], tab_width: usize) -> usize {
    widest_row(&atoms_of(spans), tab_width)
}

/// [`natural_width`] where every tab takes `tab_width` columns, wherever it stands.
pub fn natural_width_with_fixed_tabs(spans: &[Span], tab_width: usize) -> usize {
    let mut atoms = atoms_of(spans);
    fix_tabs(&mut atoms, tab_width);
    widest_row(&atoms, tab_width)
}

fn widest_row(atoms: &[Atom], tab_width: usize) -> usize {
    let mut widest = 0usize;
    let mut col = 0usize;
    for atom in atoms {
        match atom.class {
            Class::Newline => col = 0,
            Class::Tab => col += tab_cols(atom, col, tab_width),
            _ => col += atom.cols,
        }
        widest = widest.max(col);
    }
    widest
}

/// Cuts `text` to at most `max_cols` columns; when it is cut, the last column holds an ellipsis.
/// The result is never wider than `max_cols`.
pub fn truncate_with_ellipsis(text: &str, max_cols: usize) -> String {
    if str_width(text) <= max_cols {
        return text.to_string();
    }
    if max_cols == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for cluster in graphemes(text) {
        let cols = grapheme_width(cluster);
        if used + cols > max_cols - 1 {
            break;
        }
        out.push_str(cluster);
        used += cols;
    }
    out.push_str(ELLIPSIS);
    out
}

/// [`truncate_with_ellipsis`] for styled text: the ellipsis takes the style of the last kept
/// cluster. Tabs and newlines are not interpreted (they count as 0 columns and are kept).
pub fn truncate_spans(spans: &[Span], max_cols: usize) -> Vec<Span> {
    let total: usize = spans.iter().map(Span::width).sum();
    if total <= max_cols {
        return spans.to_vec();
    }
    if max_cols == 0 {
        return Vec::new();
    }
    let budget = max_cols - 1;
    let mut out: Vec<Span> = Vec::new();
    let mut used = 0usize;
    let mut style = spans.first().map(|span| span.style).unwrap_or_default();
    'outer: for span in spans {
        let mut kept = String::new();
        for cluster in graphemes(&span.text) {
            let cols = grapheme_width(cluster);
            if used + cols > budget {
                if !kept.is_empty() {
                    out.push(Span::new(kept, span.style));
                }
                style = span.style;
                break 'outer;
            }
            kept.push_str(cluster);
            used += cols;
        }
        style = span.style;
        if !kept.is_empty() {
            out.push(Span::new(kept, span.style));
        }
    }
    out.push(Span::new(ELLIPSIS, style));
    out
}

/// Cuts `spans` to `max_cols` columns in the middle: three dots between the front, which gets the
/// smaller half of the other columns, and the back; nothing when there is no column beside the
/// dots. A cluster of two columns that an edge of the cut divides is kept, so the row can be wider
/// than `max_cols` by a column or two, but a back of one column holds no such cluster. The dots
/// take the style of the last cluster of the front, or of the text's first.
pub fn truncate_middle(spans: &[Span], max_cols: usize) -> Vec<Span> {
    truncate_middle_with_dots(spans, max_cols, None)
}

/// [`truncate_middle`] with the style of the dots, when there is one.
pub(crate) fn truncate_middle_with_dots(
    spans: &[Span],
    max_cols: usize,
    dots: Option<Style>,
) -> Vec<Span> {
    const DOTS: &str = "...";
    let total: usize = spans.iter().map(Span::width).sum();
    if total <= max_cols {
        return spans.to_vec();
    }
    let Some(kept) = max_cols.checked_sub(DOTS.len()).filter(|&cols| cols > 0) else {
        return Vec::new();
    };
    let front = kept / 2;
    let back = kept - front;
    let back_start = total - back;
    let (mut before, mut after): (Vec<Span>, Vec<Span>) = (Vec::new(), Vec::new());
    let (mut at, mut front_cols) = (0, 0);
    for span in spans {
        let (mut first, mut last) = (String::new(), String::new());
        for cluster in graphemes(&span.text) {
            let cols = grapheme_width(cluster);
            if at < front {
                first.push_str(cluster);
                front_cols += cols;
            } else if at + cols > back_start
                && cols <= back
                && front_cols + DOTS.len() + at < max_cols + back_start
            {
                last.push_str(cluster);
            }
            at += cols;
        }
        for (part, list) in [(first, &mut before), (last, &mut after)] {
            if !part.is_empty() {
                list.push(Span::new(part, span.style));
            }
        }
    }
    let style = dots.or(before.last().or(spans.first()).map(|span| span.style));
    before.push(Span::new(DOTS, style.unwrap_or_default()));
    before.append(&mut after);
    before
}

/// Soft rows of one logical line of plain text for an editor: the rows tile `text`
/// (`rows[0].start == 0`, `rows[k].end == rows[k + 1].start`, the last row ends at `text.len()`)
/// and the whitespace that does not fit stays at the end of its row. Word wrap; `text` should
/// not contain `\n` (a newline ends a row and is not part of any range).
pub fn soft_rows(text: &str, width: usize, tab_width: usize) -> Vec<Range<usize>> {
    let atoms = atoms_of(&[Span::plain(text)]);
    let rows = flow(&atoms, width, WrapMode::Word, tab_width);
    let boundary = |index: usize| atoms.get(index).map_or(text.len(), |atom| atom.start);
    let mut out: Vec<Range<usize>> = Vec::with_capacity(rows.len());
    for (k, row) in rows.iter().enumerate() {
        let start = if k == 0 { 0 } else { boundary(row.first) };
        let end = if k + 1 == rows.len() {
            text.len()
        } else {
            boundary(row.last)
        };
        out.push(start..end.max(start));
    }
    out
}

/// The display column of byte offset `at` in `text[row_start..]`, measured from the start of the
/// row with tab stops every `tab_width` columns.
pub fn column_of(text: &str, row_start: usize, at: usize, tab_width: usize) -> usize {
    let mut col = 0usize;
    for (offset, cluster) in grapheme_indices(&text[row_start..]) {
        if row_start + offset >= at {
            break;
        }
        col += if cluster == "\t" {
            tab_advance(col, tab_width)
        } else {
            grapheme_width(cluster)
        };
    }
    col
}

/// The byte offset in `row` of `text` whose column is the greatest one not past `col`; the
/// result is a cluster boundary and never beyond the row end.
pub fn offset_at_column(text: &str, row: Range<usize>, col: usize, tab_width: usize) -> usize {
    let mut used = 0usize;
    for (offset, cluster) in grapheme_indices(&text[row.start..row.end]) {
        let cols = if cluster == "\t" {
            tab_advance(used, tab_width)
        } else {
            grapheme_width(cluster)
        };
        if used + cols > col {
            return row.start + offset;
        }
        used += cols;
    }
    row.end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lines: &[Line]) -> Vec<String> {
        lines.iter().map(Line::text).collect()
    }

    fn plain(text: &str) -> Vec<Span> {
        vec![Span::plain(text)]
    }

    const WRAP_RECORD: &str = include_str!("../../../lanes/t18/text_wrap_probe.out");

    fn numbers(list: &str) -> Vec<usize> {
        let words = list.split_whitespace();
        words.map(|word| word.parse().unwrap()).collect()
    }

    /// Every character of the basic plane that is no control character.
    #[test]
    fn a_row_ends_after_the_recorded_marks() {
        let recorded = WRAP_RECORD
            .lines()
            .find_map(|line| line.strip_prefix("breakAfter\t"))
            .unwrap();
        let recorded: Vec<Vec<usize>> = recorded
            .split(' ')
            .map(|range| numbers(&range.replace('-', " ")))
            .collect();
        for c in (' '..='~').chain('\u{a0}'..='\u{fffd}') {
            let code = c as usize;
            let expected = recorded.iter().any(|r| (r[0]..=r[1]).contains(&code));
            let found = may_part(script_of(c), script_of('b'));
            assert_eq!(found, expected, "{code:x}");
        }
    }

    /// Every pair of 23 characters of different scripts (two of the 25 recorded ones, conjoining
    /// Hangul, join their neighbours to one cluster and are left out).
    #[test]
    fn a_row_ends_between_the_recorded_scripts() {
        let list = |label: &str| {
            let head = format!("{label}\t");
            let line = WRAP_RECORD
                .lines()
                .find_map(|line| line.strip_prefix(&head));
            numbers(&line.unwrap().replace('-', " "))
        };
        let of = |code: usize| script_of(char::from_u32(code as u32).unwrap());
        let mut kinds = list("kinds");
        kinds.retain(|code| ![0x1100, 0xa960].contains(code));
        let pairs = list("breakBetween");
        for &before in &kinds {
            for &after in &kinds {
                let expected = pairs.chunks(2).any(|pair| pair == [before, after]);
                let found = may_part(of(before), of(after));
                assert_eq!(found, expected, "{before:x} {after:x}");
            }
        }
    }

    /// The widths of the rows of 174 texts at the widths 1 to 14, a tab as two columns wherever it
    /// stands. Not compared: tabs and wide characters in a row of one column. Twelve of the lists
    /// differ: where a part is cut after a wide character, the original loses a column,
    /// down to a row that starts in the middle of a wide character; that is not taken over.
    #[test]
    fn rows_broken_at_marks_are_as_recorded() {
        let opts = WrapOptions {
            mode: WrapMode::WordOrMark,
            tab_width: 2,
            ..WrapOptions::default()
        };
        let (mut compared, mut unequal) = (0, 0);
        for line in WRAP_RECORD.lines() {
            let Some((codes, rows)) = line
                .strip_prefix("wrap\t")
                .and_then(|rest| rest.split_once('\t'))
            else {
                continue;
            };
            let text: String = numbers(codes)
                .into_iter()
                .map(|code| char::from_u32(code as u32).unwrap())
                .collect();
            let wide = text.chars().any(|c| str_width(&c.to_string()) > 1);
            for (index, recorded) in rows.split(';').enumerate() {
                if (wide || text.contains('\t')) && index == 0 {
                    continue;
                }
                let found = wrap_with_fixed_tabs(&plain(&text), index + 1, &opts);
                let found: Vec<usize> = found.iter().map(Line::width).collect();
                let recorded = numbers(recorded);
                if found != recorded {
                    let at = index + 1;
                    assert!(wide, "{text:?} at {at}: {found:?} for {recorded:?}");
                    unequal += 1;
                }
                compared += 1;
            }
        }
        assert_eq!(unequal, 12);
        assert!(compared > 2300, "{compared}");
    }

    #[test]
    fn empty_input_is_one_empty_row() {
        assert_eq!(texts(&wrap(&[], 10)), vec![""]);
        assert_eq!(texts(&wrap(&plain(""), 10)), vec![""]);
    }

    #[test]
    fn words_wrap_at_spaces_and_trailing_space_is_trimmed() {
        let rows = wrap(&plain("hello brave new world"), 11);
        assert_eq!(texts(&rows), vec!["hello brave", "new world"]);
        let rows = wrap(&plain("aaa bbb ccc"), 7);
        assert_eq!(texts(&rows), vec!["aaa bbb", "ccc"]);
        let rows = wrap(&plain("aaa bbb ccc"), 6);
        assert_eq!(texts(&rows), vec!["aaa", "bbb", "ccc"]);
    }

    #[test]
    fn hanging_whitespace_is_dropped_and_fitting_whitespace_is_kept_when_not_trimming() {
        let opts = WrapOptions {
            trim_wrapped: false,
            ..WrapOptions::default()
        };
        let rows = wrap_with(&plain("abcd  efgh"), 4, &opts);
        assert_eq!(texts(&rows), vec!["abcd", "efgh"]);
        let rows = wrap_with(&plain("ab cd"), 4, &opts);
        assert_eq!(texts(&rows), vec!["ab ", "cd"]);
        let rows = wrap(&plain("ab cd"), 4);
        assert_eq!(texts(&rows), vec!["ab", "cd"]);
        let rows = wrap(&plain("ab    "), 3);
        assert_eq!(texts(&rows), vec!["ab "]);
    }

    #[test]
    fn char_mode_breaks_before_whitespace_that_does_not_fit() {
        let opts = WrapOptions {
            mode: WrapMode::Char,
            trim_wrapped: false,
            ..Default::default()
        };
        let rows = wrap_with(&plain("abcd efgh"), 4, &opts);
        assert_eq!(texts(&rows), vec!["abcd", " efg", "h"]);
        let rows = wrap_with(&plain("a\tb"), 3, &opts);
        assert_eq!(texts(&rows), vec!["a", "b"]);
    }

    #[test]
    fn long_word_breaks_by_cluster() {
        let rows = wrap(&plain("abcdefghij"), 4);
        assert_eq!(texts(&rows), vec!["abcd", "efgh", "ij"]);
        let rows = wrap(&plain("ab abcdefghij"), 4);
        assert_eq!(texts(&rows), vec!["ab", "abcd", "efgh", "ij"]);
    }

    #[test]
    fn char_mode_breaks_where_the_row_is_full() {
        let opts = WrapOptions {
            mode: WrapMode::Char,
            ..WrapOptions::default()
        };
        let rows = wrap_with(&plain("ab cdefgh"), 4, &opts);
        assert_eq!(texts(&rows), vec!["ab c", "defg", "h"]);
    }

    #[test]
    fn no_wrap_keeps_long_rows_and_honours_hard_breaks() {
        let opts = WrapOptions {
            mode: WrapMode::NoWrap,
            ..WrapOptions::default()
        };
        let rows = wrap_with(&plain("abcdefghij\nxy"), 4, &opts);
        assert_eq!(texts(&rows), vec!["abcdefghij", "xy"]);
    }

    #[test]
    fn hard_breaks_make_rows_including_empty_ones() {
        let rows = wrap(&plain("a\n\nb\n"), 10);
        assert_eq!(texts(&rows), vec!["a", "", "b", ""]);
        let rows = wrap(&plain("a\r\nb"), 10);
        assert_eq!(texts(&rows), vec!["a", "b"]);
    }

    #[test]
    fn wide_characters_never_split_and_never_exceed_the_width() {
        let rows = wrap(&plain("\u{4f60}\u{597d}\u{4e16}\u{754c}\u{4f60}"), 5);
        assert_eq!(
            texts(&rows),
            vec!["\u{4f60}\u{597d}", "\u{4e16}\u{754c}", "\u{4f60}"]
        );
        for row in &rows {
            assert!(row.width() <= 5);
        }
        let rows = wrap(&plain("ab\u{4f60}cd"), 3);
        assert_eq!(texts(&rows), vec!["ab", "\u{4f60}", "cd"]);
    }

    #[test]
    fn wide_cluster_wider_than_the_row_is_placed_alone() {
        let rows = wrap(&plain("\u{4f60}\u{597d}"), 1);
        assert_eq!(texts(&rows), vec!["\u{4f60}", "\u{597d}"]);
    }

    #[test]
    fn cjk_text_wraps_between_clusters_after_latin_words() {
        let rows = wrap(&plain("hi \u{4f60}\u{597d}\u{4e16}\u{754c}"), 7);
        assert_eq!(
            texts(&rows),
            vec!["hi \u{4f60}\u{597d}", "\u{4e16}\u{754c}"]
        );
    }

    #[test]
    fn closing_punctuation_does_not_start_a_row() {
        let rows = wrap(&plain("\u{4f60}\u{597d}\u{ff0c}\u{4e16}"), 4);
        assert_eq!(
            texts(&rows),
            vec!["\u{4f60}", "\u{597d}\u{ff0c}", "\u{4e16}"]
        );
    }

    #[test]
    fn combining_marks_stay_with_their_base() {
        let text = "e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}";
        let rows = wrap(&plain(text), 2);
        assert_eq!(
            texts(&rows),
            vec!["e\u{301}e\u{301}", "e\u{301}e\u{301}", "e\u{301}"]
        );
        for row in &rows {
            assert!(row.width() <= 2);
        }
    }

    #[test]
    fn joined_sequences_are_single_wide_clusters() {
        // two consonants of Devanagari, held together by a virama and a joiner
        let joined = "\u{915}\u{94d}\u{200d}\u{937}";
        assert_eq!(crate::width::graphemes(joined).count(), 1);
        let text = format!("{joined}{joined}{joined}");
        let rows = wrap(&plain(&text), 4);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text(), format!("{joined}{joined}"));
        assert_eq!(rows[1].text(), joined);
    }

    #[test]
    fn tabs_expand_to_stops_measured_from_the_row_start() {
        let rows = wrap(&plain("a\tb"), 20);
        assert_eq!(texts(&rows), vec!["a   b"]);
        let rows = wrap(&plain("abcd\tb"), 20);
        assert_eq!(texts(&rows), vec!["abcd    b"]);
        let opts = WrapOptions {
            tab_width: 8,
            ..WrapOptions::default()
        };
        let rows = wrap_with(&plain("ab\tc"), 20, &opts);
        assert_eq!(texts(&rows), vec!["ab      c"]);
        assert_eq!(natural_width(&plain("ab\tc"), 8), 9);
    }

    #[test]
    fn control_characters_are_dropped() {
        let rows = wrap(&plain("a\u{1b}[31mb\u{7}c"), 20);
        assert_eq!(texts(&rows), vec!["a[31mbc"]);
    }

    #[test]
    fn styles_are_preserved_across_spans_and_breaks() {
        let bold = Style::new().fg(crate::cell::Color::Indexed(1));
        let spans = vec![
            Span::plain("aa "),
            Span::new("bbbb", bold),
            Span::plain(" cc"),
        ];
        let rows = wrap(&spans, 5);
        assert_eq!(texts(&rows), vec!["aa", "bbbb", "cc"]);
        assert_eq!(rows[0].spans, vec![Span::plain("aa")]);
        assert_eq!(rows[1].spans, vec![Span::new("bbbb", bold)]);
        assert_eq!(rows[2].spans, vec![Span::plain("cc")]);
        let joined = wrap(&spans, 20);
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].spans.len(), 3);
        assert_eq!(joined[0].spans[1], Span::new("bbbb", bold));
    }

    #[test]
    fn a_word_split_across_spans_stays_one_word() {
        let other = Style::new().fg(crate::cell::Color::Indexed(2));
        let spans = vec![
            Span::plain("ab"),
            Span::new("cd", other),
            Span::plain(" ef"),
        ];
        let rows = wrap(&spans, 5);
        assert_eq!(texts(&rows), vec!["abcd", "ef"]);
        assert_eq!(
            rows[0].spans,
            vec![Span::plain("ab"), Span::new("cd", other)]
        );
    }

    #[test]
    fn metadata_is_kept_on_continuation_rows() {
        let line = Line::with_meta(
            plain("abcdef"),
            LineMeta::Code {
                lang: Some("rust".into()),
            },
        );
        let rows = wrap_line(
            &line,
            4,
            &WrapOptions {
                mode: WrapMode::Char,
                ..Default::default()
            },
        );
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.meta == line.meta));
    }

    #[test]
    fn rows_never_exceed_the_width_for_assorted_inputs() {
        let samples = [
            "the quick brown fox jumps over the lazy dog",
            "supercalifragilisticexpialidocious and more",
            "\u{4f60}\u{597d} world \u{4e16}\u{754c} \u{20000} e\u{301} tab\there",
            "   leading spaces and  double  spaces   ",
        ];
        for sample in samples {
            for width in 1..30 {
                for mode in [WrapMode::Word, WrapMode::Char] {
                    let opts = WrapOptions {
                        mode,
                        ..WrapOptions::default()
                    };
                    let rows = wrap_with(&plain(sample), width, &opts);
                    assert!(!rows.is_empty());
                    for row in &rows {
                        // a single wide cluster may exceed a width of 1
                        assert!(
                            row.width() <= width.max(2),
                            "{sample:?} at {width}: {row:?}"
                        );
                    }
                    let kept: String = rows.iter().map(Line::text).collect();
                    let squeezed = |s: &str| s.split_whitespace().collect::<String>();
                    let expected = sample.replace('\t', " ");
                    assert_eq!(squeezed(&kept), squeezed(&expected));
                }
            }
        }
    }

    #[test]
    fn truncate_with_ellipsis_fits_and_marks_the_cut() {
        assert_eq!(truncate_with_ellipsis("hello", 10), "hello");
        assert_eq!(truncate_with_ellipsis("hello", 5), "hello");
        assert_eq!(truncate_with_ellipsis("hello world", 8), "hello w\u{2026}");
        assert_eq!(truncate_with_ellipsis("hello", 1), "\u{2026}");
        assert_eq!(truncate_with_ellipsis("hello", 0), "");
        assert_eq!(
            truncate_with_ellipsis("\u{4f60}\u{597d}\u{4e16}", 4),
            "\u{4f60}\u{2026}"
        );
        assert_eq!(
            truncate_with_ellipsis("\u{4f60}\u{597d}\u{4e16}", 6),
            "\u{4f60}\u{597d}\u{4e16}"
        );
        for width in 0..12 {
            let out = truncate_with_ellipsis("a\u{4f60}b\u{597d}cde\u{301}fgh", width);
            assert!(str_width(&out) <= width, "{out:?} at {width}");
        }
    }

    #[test]
    fn truncate_spans_keeps_styles() {
        let red = Style::new().fg(crate::cell::Color::Indexed(1));
        let spans = vec![Span::plain("abc"), Span::new("defgh", red)];
        let out = truncate_spans(&spans, 6);
        assert_eq!(
            out,
            vec![
                Span::plain("abc"),
                Span::new("de", red),
                Span::new("\u{2026}", red)
            ]
        );
        assert_eq!(truncate_spans(&spans, 8), spans);
        assert!(truncate_spans(&spans, 0).is_empty());
        let out = truncate_spans(&spans, 3);
        assert_eq!(out, vec![Span::plain("ab"), Span::plain("\u{2026}")]);
    }

    #[test]
    fn soft_rows_tile_the_text() {
        let text = "hello brave new world";
        let rows = soft_rows(text, 11, 4);
        assert_eq!(rows, vec![0..12, 12..21]);
        assert_eq!(&text[rows[0].clone()], "hello brave ");
        for width in 1..25 {
            let rows = soft_rows(text, width, 4);
            assert_eq!(rows.first().map(|r| r.start), Some(0));
            assert_eq!(rows.last().map(|r| r.end), Some(text.len()));
            for pair in rows.windows(2) {
                assert_eq!(pair[0].end, pair[1].start);
            }
        }
        assert_eq!(soft_rows("", 5, 4), vec![0..0]);
    }

    #[test]
    fn column_and_offset_round_trip() {
        let text = "a\u{4f60}\tb";
        assert_eq!(column_of(text, 0, 0, 4), 0);
        assert_eq!(column_of(text, 0, 1, 4), 1);
        assert_eq!(column_of(text, 0, 4, 4), 3);
        assert_eq!(column_of(text, 0, 5, 4), 4);
        assert_eq!(offset_at_column(text, 0..text.len(), 0, 4), 0);
        assert_eq!(offset_at_column(text, 0..text.len(), 2, 4), 1);
        assert_eq!(offset_at_column(text, 0..text.len(), 3, 4), 4);
        assert_eq!(offset_at_column(text, 0..text.len(), 99, 4), text.len());
    }

    #[test]
    fn natural_width_is_the_widest_hard_row() {
        assert_eq!(natural_width(&plain("ab\nabcd\nabc"), 4), 4);
        assert_eq!(natural_width(&plain(""), 4), 0);
        assert_eq!(natural_width(&plain("\u{4f60}\u{597d}"), 4), 4);
    }

    #[test]
    fn wrap_plain_returns_strings() {
        assert_eq!(wrap_plain("one two three", 7), vec!["one two", "three"]);
    }
}
