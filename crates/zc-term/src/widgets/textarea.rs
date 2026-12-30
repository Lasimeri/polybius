//! A multi-line text editor: the prompt input of the TypeScript TUI (`textarea` element of
//! `app-input-pane.tsx`) as a plain state struct.
//!
//! The text is a list of lines; a position is a line and a byte offset that always lies on a
//! grapheme boundary, so every motion and deletion works on whole clusters (an accented letter,
//! an emoji family, a Hangul syllable is one step). The editor soft-wraps at the width it was last
//! drawn with (one column is kept free for the cursor at the end of a line); up and down move by
//! visual row and keep a goal column across rows of different length.
//!
//! Keys (see [`TextArea::handle`], which returns an [`Outcome`]):
//!
//! | keys | action |
//! |---|---|
//! | printable text | insert (replaces the selection) |
//! | Enter | [`Outcome::Submit`] |
//! | Shift+Enter, Alt+Enter, Ctrl+J | newline (the TypeScript bindings submit on a line feed; the decoder reports Ctrl+J as its own key, so it inserts a newline here) |
//! | Left, Right, Ctrl+B, Ctrl+F | one grapheme |
//! | Ctrl or Alt + Left, Right; Alt+B, Alt+F | one word |
//! | Home, End, Ctrl+A, Ctrl+E | line start and end |
//! | Ctrl+Home, Ctrl+End, Alt+`<`, Alt+`>` | start and end of the text |
//! | Up, Down, Ctrl+P, Ctrl+N | one visual row; on the first or last row [`Outcome::HistoryPrev`] and [`Outcome::HistoryNext`] |
//! | PageUp, PageDown | one page of rows |
//! | Shift + any motion | extends the selection; Ctrl+Shift+A selects all |
//! | Backspace, Ctrl+H; Delete, Ctrl+D | delete a grapheme (Ctrl+D on an empty text is [`Outcome::Ignored`]) |
//! | Ctrl+W, Ctrl+Backspace, Alt+Backspace; Alt+D, Ctrl+Delete | kill a word back, forward |
//! | Ctrl+K, Ctrl+U | kill to the end, to the start of the line (a line break at the edge) |
//! | Ctrl+X | cut the selection |
//! | Ctrl+Y, Alt+Y | yank, then replace the yank with the previous kill |
//! | Ctrl+Z, Ctrl+Shift+Z | undo, redo |
//! | Escape | clears the selection |
//!
//! Kills append to the kill ring entry of the previous kill when they follow each other. Undo
//! groups a run of typed characters (split at whitespace), a run of backspaces or a run of
//! deletes into one step; every other command is one step.
//!
//! Drawing: [`TextArea::node`] gives a node whose painter wraps the text at the width it is
//! given, scrolls to keep the cursor row visible and sets the terminal cursor. The width, height
//! and scroll row are remembered in a shared cell (that is how up/down know the wrap width after
//! the first frame). [`TextArea::lines_for_render`] gives the wrapped rows for any other use.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::cell::Style;
use crate::event::{Event, KeyCode, KeyEvent, Mods};
use crate::node::{Node, Size};
use crate::theme::{Role, Theme};
use crate::width::{floor_grapheme_boundary, grapheme_indices, grapheme_width};
use crate::wrap::{
    Line, Span, WrapMode, WrapOptions, column_of, offset_at_column, soft_rows, wrap_with,
};

/// Most undo steps kept.
const MAX_UNDO: usize = 500;
/// Most kill ring entries kept.
const MAX_RING: usize = 30;
/// Wrap width assumed before the first frame.
const DEFAULT_WIDTH: usize = 80;
/// Page size assumed before the first frame.
const DEFAULT_PAGE: usize = 8;

/// A position in the text: a line and a byte offset in it (always on a grapheme boundary).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    /// Line index, from 0.
    pub line: usize,
    /// Byte offset in the line.
    pub col: usize,
}

/// What a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The key is not for the editor (the caller may use it).
    Ignored,
    /// The key was used and the text is unchanged (a motion, a selection change, a no-op edit).
    Handled,
    /// The key was used and the text changed.
    Changed,
    /// Enter: the caller should submit the text.
    Submit,
    /// Up on the first visual row: the caller may recall the previous history entry.
    HistoryPrev,
    /// Down on the last visual row: the caller may recall the next history entry.
    HistoryNext,
}

/// The styles of a text area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextAreaStyles {
    /// The text (and the background of the whole area).
    pub text: Style,
    /// Selected text.
    pub selection: Style,
    /// The placeholder shown while the text is empty.
    pub placeholder: Style,
}

impl Default for TextAreaStyles {
    fn default() -> Self {
        TextAreaStyles {
            text: Style::new(),
            selection: Style::new().reverse(),
            placeholder: Style::new().dim(),
        }
    }
}

impl TextAreaStyles {
    /// The styles of a theme: text colour, selection colours, muted placeholder.
    pub fn from_theme(theme: &Theme) -> TextAreaStyles {
        TextAreaStyles {
            text: theme.style(Role::Text),
            selection: theme.style(Role::Selection),
            placeholder: theme.style(Role::Placeholder),
        }
    }
}

/// The part of the editor that drawing needs (cloned into the painter, without the history).
#[derive(Clone, Debug)]
struct Content {
    lines: Vec<String>,
    cursor: Pos,
    anchor: Option<Pos>,
    styles: TextAreaStyles,
    placeholder: String,
    tab_width: usize,
}

fn effective_width(width: usize) -> usize {
    width.saturating_sub(1).max(1)
}

impl Content {
    fn is_empty(&self) -> bool {
        self.lines.len() == 1 && self.lines[0].is_empty()
    }

    fn end(&self) -> Pos {
        let line = self.lines.len() - 1;
        Pos {
            line,
            col: self.lines[line].len(),
        }
    }

    fn selection(&self) -> Option<(Pos, Pos)> {
        let anchor = self.anchor?;
        match anchor.cmp(&self.cursor) {
            std::cmp::Ordering::Less => Some((anchor, self.cursor)),
            std::cmp::Ordering::Greater => Some((self.cursor, anchor)),
            std::cmp::Ordering::Equal => None,
        }
    }

    /// The selection style laid over the text style, so a text background shows through.
    fn selected_style(&self) -> Style {
        self.styles.text.patch(self.styles.selection)
    }

    fn tab_advance(&self, col: usize) -> usize {
        let stop = self.tab_width.max(1);
        stop - col % stop
    }

    fn line_selection(&self, index: usize) -> (Option<Range<usize>>, bool) {
        let Some((start, end)) = self.selection() else {
            return (None, false);
        };
        if index < start.line || index > end.line {
            return (None, false);
        }
        let from = if index == start.line { start.col } else { 0 };
        let to = if index == end.line {
            end.col
        } else {
            self.lines[index].len()
        };
        (Some(from..to), index < end.line)
    }

    /// The row containing byte offset `col` of a line whose soft rows are `rows`.
    fn row_index(rows: &[Range<usize>], col: usize) -> usize {
        rows.iter().rposition(|row| row.start <= col).unwrap_or(0)
    }

    fn row_count(&self, width: usize) -> usize {
        let eff = effective_width(width);
        self.lines
            .iter()
            .map(|line| soft_rows(line, eff, self.tab_width).len())
            .sum()
    }

    /// The cursor's `(column, row)` among the soft-wrapped rows of the whole text.
    fn cursor_cell(&self, width: usize) -> (usize, usize) {
        let eff = effective_width(width);
        let mut row = 0;
        for line in &self.lines[..self.cursor.line] {
            row += soft_rows(line, eff, self.tab_width).len();
        }
        let line = &self.lines[self.cursor.line];
        let rows = soft_rows(line, eff, self.tab_width);
        let index = Content::row_index(&rows, self.cursor.col);
        let col = column_of(line, rows[index].start, self.cursor.col, self.tab_width);
        (col, row + index)
    }

    fn row_spans(
        &self,
        line: &str,
        row: Range<usize>,
        selected: Option<&Range<usize>>,
        limit: usize,
    ) -> Vec<Span> {
        let mut spans: Vec<Span> = Vec::new();
        let mut col = 0usize;
        for (offset, cluster) in grapheme_indices(&line[row.clone()]) {
            let at = row.start + offset;
            let style = if selected.is_some_and(|range| range.contains(&at)) {
                self.selected_style()
            } else {
                self.styles.text
            };
            let (text, cols) = if cluster == "\t" {
                let advance = self.tab_advance(col);
                (" ".repeat(advance), advance)
            } else {
                (cluster.to_string(), grapheme_width(cluster))
            };
            if cols == 0 {
                continue;
            }
            if col + cols > limit {
                break;
            }
            match spans.last_mut() {
                Some(last) if last.style == style => last.text.push_str(&text),
                _ => spans.push(Span::new(text, style)),
            }
            col += cols;
        }
        spans
    }

    fn lines(&self, width: usize) -> Vec<Line> {
        if self.is_empty() && !self.placeholder.is_empty() {
            let opts = WrapOptions {
                mode: WrapMode::Word,
                tab_width: self.tab_width,
                trim_wrapped: true,
            };
            let style = self.styles.text.patch(self.styles.placeholder);
            return wrap_with(
                &[Span::new(self.placeholder.clone(), style)],
                width.max(1),
                &opts,
            );
        }
        let eff = effective_width(width);
        let mut out = Vec::new();
        for (index, line) in self.lines.iter().enumerate() {
            let rows = soft_rows(line, eff, self.tab_width);
            let (selected, newline_selected) = self.line_selection(index);
            let last = rows.len() - 1;
            for (k, row) in rows.into_iter().enumerate() {
                let mut spans = self.row_spans(line, row, selected.as_ref(), width);
                if newline_selected && k == last {
                    let used: usize = spans.iter().map(Span::width).sum();
                    if used < width {
                        spans.push(Span::new(" ", self.selected_style()));
                    }
                }
                out.push(Line::new(spans));
            }
        }
        out
    }
}

#[derive(Clone, Debug)]
struct Edit {
    at: Pos,
    removed: String,
    inserted: String,
    before: (Pos, Option<Pos>),
    after: Pos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Typing,
    Backspace,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    None,
    Kill,
    Yank,
}

#[derive(Debug, Default)]
struct View {
    width: AtomicUsize,
    height: AtomicUsize,
    top: AtomicUsize,
}

/// The end position of `text` inserted at `at`.
fn end_of(at: Pos, text: &str) -> Pos {
    match text.rfind('\n') {
        None => Pos {
            line: at.line,
            col: at.col + text.len(),
        },
        Some(index) => Pos {
            line: at.line + text.matches('\n').count(),
            col: text.len() - index - 1,
        },
    }
}

fn prev_boundary(line: &str, col: usize) -> usize {
    grapheme_indices(&line[..col])
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next_boundary(line: &str, col: usize) -> usize {
    grapheme_indices(&line[col..])
        .nth(1)
        .map_or(line.len(), |(index, _)| col + index)
}

/// 0 for whitespace, 1 for word characters, 2 for punctuation.
fn class_of(cluster: &str) -> u8 {
    let c = cluster.chars().next().unwrap_or(' ');
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

fn sanitize(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

fn done(changed: bool) -> Outcome {
    if changed {
        Outcome::Changed
    } else {
        Outcome::Handled
    }
}

fn merge(last: &mut Edit, new: &Edit, run: Run) -> bool {
    match run {
        Run::Typing => {
            let breaks = new.inserted.starts_with(char::is_whitespace)
                && !last.inserted.ends_with(char::is_whitespace);
            if new.removed.is_empty()
                && !last.inserted.is_empty()
                && !new.inserted.contains('\n')
                && new.at == end_of(last.at, &last.inserted)
                && !breaks
            {
                last.inserted.push_str(&new.inserted);
                last.after = new.after;
                return true;
            }
            false
        }
        Run::Backspace => {
            if new.inserted.is_empty()
                && last.inserted.is_empty()
                && !new.removed.contains('\n')
                && end_of(new.at, &new.removed) == last.at
            {
                last.at = new.at;
                last.removed.insert_str(0, &new.removed);
                last.after = new.after;
                return true;
            }
            false
        }
        Run::Delete => {
            if new.inserted.is_empty()
                && last.inserted.is_empty()
                && !new.removed.contains('\n')
                && new.at == last.at
            {
                last.removed.push_str(&new.removed);
                last.after = new.after;
                return true;
            }
            false
        }
    }
}

/// The editor state: text, cursor, selection, undo history and kill ring.
#[derive(Debug)]
pub struct TextArea {
    doc: Content,
    goal: Option<usize>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    run: Option<Run>,
    action: Action,
    ring: Vec<String>,
    yank: Option<(Pos, usize)>,
    view: Arc<View>,
}

impl Clone for TextArea {
    fn clone(&self) -> Self {
        TextArea {
            doc: self.doc.clone(),
            goal: self.goal,
            undo: self.undo.clone(),
            redo: self.redo.clone(),
            run: self.run,
            action: self.action,
            ring: self.ring.clone(),
            yank: self.yank,
            view: Arc::new(View {
                width: AtomicUsize::new(self.view.width.load(Ordering::Relaxed)),
                height: AtomicUsize::new(self.view.height.load(Ordering::Relaxed)),
                top: AtomicUsize::new(self.view.top.load(Ordering::Relaxed)),
            }),
        }
    }
}

impl Default for TextArea {
    fn default() -> Self {
        TextArea::new()
    }
}

impl TextArea {
    /// An empty editor.
    pub fn new() -> TextArea {
        TextArea {
            doc: Content {
                lines: vec![String::new()],
                cursor: Pos::default(),
                anchor: None,
                styles: TextAreaStyles::default(),
                placeholder: String::new(),
                tab_width: 4,
            },
            goal: None,
            undo: Vec::new(),
            redo: Vec::new(),
            run: None,
            action: Action::None,
            ring: Vec::new(),
            yank: None,
            view: Arc::new(View::default()),
        }
    }

    /// An editor holding `text`, cursor at the end.
    pub fn with_text(text: &str) -> TextArea {
        let mut area = TextArea::new();
        area.set_text(text);
        area
    }

    /// Sets the styles.
    pub fn with_styles(mut self, styles: TextAreaStyles) -> TextArea {
        self.doc.styles = styles;
        self
    }

    /// Sets the placeholder shown while the text is empty.
    pub fn with_placeholder(mut self, text: impl Into<String>) -> TextArea {
        self.doc.placeholder = text.into();
        self
    }

    /// Sets the distance between tab stops (default 4).
    pub fn with_tab_width(mut self, cells: usize) -> TextArea {
        self.doc.tab_width = cells;
        self
    }

    /// Tells the editor the size of the area it is drawn in (drawing does this by itself every
    /// frame); up, down and the page keys wrap and page by it.
    pub fn set_view_size(&self, width: usize, height: usize) {
        self.view.width.store(width, Ordering::Relaxed);
        self.view.height.store(height, Ordering::Relaxed);
    }

    // ---- reading ----

    /// The whole text, lines joined with `\n`.
    pub fn text(&self) -> String {
        self.doc.lines.join("\n")
    }

    /// True when the text is empty.
    pub fn is_empty(&self) -> bool {
        self.doc.is_empty()
    }

    /// Number of lines (an empty text has one).
    pub fn line_count(&self) -> usize {
        self.doc.lines.len()
    }

    /// The lines of the text.
    pub fn lines(&self) -> &[String] {
        &self.doc.lines
    }

    /// The cursor position.
    pub fn cursor(&self) -> Pos {
        self.doc.cursor
    }

    /// The cursor as a byte offset into [`TextArea::text`].
    pub fn cursor_offset(&self) -> usize {
        let before: usize = self.doc.lines[..self.doc.cursor.line]
            .iter()
            .map(|l| l.len() + 1)
            .sum();
        before + self.doc.cursor.col
    }

    /// True while a selection exists.
    pub fn has_selection(&self) -> bool {
        self.doc.selection().is_some()
    }

    /// The selection as `(start, end)`.
    pub fn selection(&self) -> Option<(Pos, Pos)> {
        self.doc.selection()
    }

    /// The selected text.
    pub fn selected_text(&self) -> Option<String> {
        self.doc
            .selection()
            .map(|(start, end)| self.slice(start, end))
    }

    fn slice(&self, start: Pos, end: Pos) -> String {
        if start.line == end.line {
            return self.doc.lines[start.line][start.col..end.col].to_string();
        }
        let mut out = String::from(&self.doc.lines[start.line][start.col..]);
        for line in &self.doc.lines[start.line + 1..end.line] {
            out.push('\n');
            out.push_str(line);
        }
        out.push('\n');
        out.push_str(&self.doc.lines[end.line][..end.col]);
        out
    }

    fn clamp(&self, pos: Pos) -> Pos {
        let line = pos.line.min(self.doc.lines.len() - 1);
        Pos {
            line,
            col: floor_grapheme_boundary(&self.doc.lines[line], pos.col),
        }
    }

    // ---- replacing the whole state ----

    /// Replaces the text (line breaks normalised), puts the cursor at the end and forgets the
    /// undo history and the selection. The kill ring stays.
    pub fn set_text(&mut self, text: &str) {
        let text = sanitize(text);
        self.doc.lines = text.split('\n').map(str::to_string).collect();
        self.doc.cursor = self.doc.end();
        self.doc.anchor = None;
        self.goal = None;
        self.undo.clear();
        self.redo.clear();
        self.run = None;
        self.action = Action::None;
        self.view.top.store(0, Ordering::Relaxed);
    }

    /// Moves the cursor (clamped to the text and to a grapheme boundary) and drops the selection.
    pub fn set_cursor(&mut self, pos: Pos) {
        let pos = self.clamp(pos);
        self.begin();
        self.doc.anchor = None;
        self.doc.cursor = pos;
        self.goal = None;
        self.run = None;
    }

    /// Moves the cursor to a byte offset of [`TextArea::text`].
    pub fn set_cursor_offset(&mut self, offset: usize) {
        let mut rest = offset;
        let mut target = self.doc.end();
        for (index, line) in self.doc.lines.iter().enumerate() {
            if rest <= line.len() {
                target = Pos {
                    line: index,
                    col: rest,
                };
                break;
            }
            rest -= line.len() + 1;
        }
        self.set_cursor(target);
    }

    // ---- the one place that changes text ----

    fn begin(&mut self) -> Action {
        std::mem::replace(&mut self.action, Action::None)
    }

    fn apply_raw(&mut self, start: Pos, end: Pos, text: &str) -> Pos {
        let head = self.doc.lines[start.line][..start.col].to_string();
        let tail = self.doc.lines[end.line][end.col..].to_string();
        let mut parts: Vec<String> = text.split('\n').map(str::to_string).collect();
        parts[0].insert_str(0, &head);
        let last = parts.len() - 1;
        let col = parts[last].len();
        parts[last].push_str(&tail);
        self.doc.lines.splice(start.line..=end.line, parts);
        Pos {
            line: start.line + last,
            col,
        }
    }

    /// Replaces `start..end` by `text`, moves the cursor behind it and records the edit.
    fn replace(&mut self, start: Pos, end: Pos, text: &str, run: Option<Run>) -> bool {
        let removed = self.slice(start, end);
        if removed.is_empty() && text.is_empty() {
            return false;
        }
        let before = (self.doc.cursor, self.doc.anchor);
        let after = self.apply_raw(start, end, text);
        self.doc.cursor = after;
        self.doc.anchor = None;
        self.goal = None;
        // The text behind the edit can fuse with it into one cluster (a joined line that starts
        // with a combining mark): the cursor never rests inside a cluster.
        self.doc.cursor = self.clamp(self.doc.cursor);
        let after = self.doc.cursor;
        self.record(
            Edit {
                at: start,
                removed,
                inserted: text.to_string(),
                before,
                after,
            },
            run,
        );
        true
    }

    fn record(&mut self, edit: Edit, run: Option<Run>) {
        self.redo.clear();
        if let (Some(run), Some(previous)) = (run, self.run)
            && run == previous
            && let Some(last) = self.undo.last_mut()
            && merge(last, &edit, run)
        {
            return;
        }
        self.undo.push(edit);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.run = run;
    }

    fn range_or_cursor(&self) -> (Pos, Pos) {
        self.doc
            .selection()
            .unwrap_or((self.doc.cursor, self.doc.cursor))
    }

    fn delete_selection(&mut self) -> bool {
        match self.doc.selection() {
            Some((start, end)) => self.replace(start, end, "", None),
            None => false,
        }
    }

    // ---- editing ----

    /// Inserts one typed character (replacing the selection). Control characters other than tab
    /// are refused; `\n` inserts a line break. Returns whether the text changed.
    pub fn insert_char(&mut self, c: char) -> bool {
        self.begin();
        if c == '\n' {
            return self.insert_newline();
        }
        if c.is_control() && c != '\t' {
            return false;
        }
        let (start, end) = self.range_or_cursor();
        let mut buffer = [0u8; 4];
        self.replace(start, end, c.encode_utf8(&mut buffer), Some(Run::Typing))
    }

    /// Inserts a line break (replacing the selection).
    pub fn insert_newline(&mut self) -> bool {
        self.begin();
        let (start, end) = self.range_or_cursor();
        self.replace(start, end, "\n", None)
    }

    /// Inserts text as one undo step (replacing the selection). Line breaks are normalised to
    /// `\n` and control characters other than tab are dropped.
    pub fn insert_str(&mut self, text: &str) -> bool {
        self.begin();
        let text = sanitize(text);
        let (start, end) = self.range_or_cursor();
        self.replace(start, end, &text, None)
    }

    /// Pastes text (same as [`TextArea::insert_str`]).
    pub fn paste(&mut self, text: &str) -> bool {
        self.insert_str(text)
    }

    /// Deletes the selection, else the grapheme before the cursor (joining lines at a line start).
    pub fn delete_backward(&mut self) -> bool {
        self.begin();
        if self.has_selection() {
            return self.delete_selection();
        }
        let cursor = self.doc.cursor;
        let start = if cursor.col > 0 {
            Pos {
                line: cursor.line,
                col: prev_boundary(&self.doc.lines[cursor.line], cursor.col),
            }
        } else if cursor.line > 0 {
            Pos {
                line: cursor.line - 1,
                col: self.doc.lines[cursor.line - 1].len(),
            }
        } else {
            return false;
        };
        self.replace(start, cursor, "", Some(Run::Backspace))
    }

    /// Deletes the selection, else the grapheme after the cursor (joining lines at a line end).
    pub fn delete_forward(&mut self) -> bool {
        self.begin();
        if self.has_selection() {
            return self.delete_selection();
        }
        let cursor = self.doc.cursor;
        let line = &self.doc.lines[cursor.line];
        let end = if cursor.col < line.len() {
            Pos {
                line: cursor.line,
                col: next_boundary(line, cursor.col),
            }
        } else if cursor.line + 1 < self.doc.lines.len() {
            Pos {
                line: cursor.line + 1,
                col: 0,
            }
        } else {
            return false;
        };
        self.replace(cursor, end, "", Some(Run::Delete))
    }

    fn kill_range(&mut self, start: Pos, end: Pos, backward: bool, append: bool) -> bool {
        let text = self.slice(start, end);
        if text.is_empty() {
            return false;
        }
        match self.ring.last_mut() {
            Some(top) if append => {
                if backward {
                    top.insert_str(0, &text);
                } else {
                    top.push_str(&text);
                }
            }
            _ => {
                self.ring.push(text);
                if self.ring.len() > MAX_RING {
                    self.ring.remove(0);
                }
            }
        }
        self.replace(start, end, "", None);
        self.action = Action::Kill;
        true
    }

    /// Kills the selection, else the word before the cursor, into the kill ring.
    pub fn delete_word_backward(&mut self) -> bool {
        let previous = self.begin();
        if let Some((start, end)) = self.doc.selection() {
            return self.kill_range(start, end, true, previous == Action::Kill);
        }
        let start = self.word_left(self.doc.cursor);
        self.kill_range(start, self.doc.cursor, true, previous == Action::Kill)
    }

    /// Kills the selection, else the word after the cursor, into the kill ring.
    pub fn delete_word_forward(&mut self) -> bool {
        let previous = self.begin();
        if let Some((start, end)) = self.doc.selection() {
            return self.kill_range(start, end, false, previous == Action::Kill);
        }
        let end = self.word_right(self.doc.cursor);
        self.kill_range(self.doc.cursor, end, false, previous == Action::Kill)
    }

    /// Kills from the cursor to the end of the line (the line break when the cursor is there).
    pub fn kill_to_line_end(&mut self) -> bool {
        let previous = self.begin();
        let cursor = self.doc.cursor;
        let end = if cursor.col < self.doc.lines[cursor.line].len() {
            Pos {
                line: cursor.line,
                col: self.doc.lines[cursor.line].len(),
            }
        } else if cursor.line + 1 < self.doc.lines.len() {
            Pos {
                line: cursor.line + 1,
                col: 0,
            }
        } else {
            return false;
        };
        self.kill_range(cursor, end, false, previous == Action::Kill)
    }

    /// Kills from the start of the line to the cursor (the line break when the cursor is there).
    pub fn kill_to_line_start(&mut self) -> bool {
        let previous = self.begin();
        let cursor = self.doc.cursor;
        let start = if cursor.col > 0 {
            Pos {
                line: cursor.line,
                col: 0,
            }
        } else if cursor.line > 0 {
            Pos {
                line: cursor.line - 1,
                col: self.doc.lines[cursor.line - 1].len(),
            }
        } else {
            return false;
        };
        self.kill_range(start, cursor, true, previous == Action::Kill)
    }

    /// Removes the selection and puts it into the kill ring (a new entry). Returns the text.
    pub fn cut(&mut self) -> Option<String> {
        self.begin();
        let (start, end) = self.doc.selection()?;
        let text = self.slice(start, end);
        self.ring.push(text.clone());
        if self.ring.len() > MAX_RING {
            self.ring.remove(0);
        }
        self.replace(start, end, "", None);
        Some(text)
    }

    /// Inserts the latest kill at the cursor (replacing the selection).
    pub fn yank(&mut self) -> bool {
        self.begin();
        let Some(text) = self.ring.last().cloned() else {
            return false;
        };
        let (start, end) = self.range_or_cursor();
        let changed = self.replace(start, end, &text, None);
        self.yank = Some((start, self.ring.len() - 1));
        self.action = Action::Yank;
        changed
    }

    /// Right after a yank: replaces the yanked text by the previous entry of the kill ring.
    pub fn yank_pop(&mut self) -> bool {
        let previous = self.begin();
        let Some((start, index)) = self.yank else {
            return false;
        };
        if previous != Action::Yank || self.ring.len() < 2 {
            return false;
        }
        let next = if index == 0 {
            self.ring.len() - 1
        } else {
            index - 1
        };
        let text = self.ring[next].clone();
        let cursor = self.doc.cursor;
        let changed = self.replace(start, cursor, &text, None);
        self.yank = Some((start, next));
        self.action = Action::Yank;
        changed
    }

    /// Undoes the last edit step. Returns false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        self.begin();
        let Some(edit) = self.undo.pop() else {
            return false;
        };
        let end = end_of(edit.at, &edit.inserted);
        self.apply_raw(edit.at, end, &edit.removed);
        self.doc.cursor = edit.before.0;
        self.doc.anchor = edit.before.1;
        self.goal = None;
        self.run = None;
        self.redo.push(edit);
        true
    }

    /// Redoes the last undone edit step. Returns false when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        self.begin();
        let Some(edit) = self.redo.pop() else {
            return false;
        };
        let end = end_of(edit.at, &edit.removed);
        self.apply_raw(edit.at, end, &edit.inserted);
        self.doc.cursor = self.clamp(edit.after);
        self.doc.anchor = None;
        self.goal = None;
        self.run = None;
        self.undo.push(edit);
        true
    }

    // ---- motions ----

    fn move_to(&mut self, target: Pos, extend: bool) {
        self.begin();
        if extend {
            if self.doc.anchor.is_none() {
                self.doc.anchor = Some(self.doc.cursor);
            }
        } else {
            self.doc.anchor = None;
        }
        self.doc.cursor = target;
        self.run = None;
    }

    fn move_horizontal(&mut self, target: Pos, extend: bool) {
        self.move_to(target, extend);
        self.goal = None;
    }

    /// Selects everything.
    pub fn select_all(&mut self) {
        self.begin();
        self.doc.anchor = Some(Pos::default());
        self.doc.cursor = self.doc.end();
        self.goal = None;
        self.run = None;
    }

    /// Drops the selection.
    pub fn clear_selection(&mut self) {
        self.doc.anchor = None;
    }

    /// One grapheme left (to the start of the selection when one exists and `extend` is false).
    pub fn move_left(&mut self, extend: bool) {
        if !extend && let Some((start, _)) = self.doc.selection() {
            self.move_horizontal(start, false);
            return;
        }
        let cursor = self.doc.cursor;
        let target = if cursor.col > 0 {
            Pos {
                line: cursor.line,
                col: prev_boundary(&self.doc.lines[cursor.line], cursor.col),
            }
        } else if cursor.line > 0 {
            Pos {
                line: cursor.line - 1,
                col: self.doc.lines[cursor.line - 1].len(),
            }
        } else {
            cursor
        };
        self.move_horizontal(target, extend);
    }

    /// One grapheme right (to the end of the selection when one exists and `extend` is false).
    pub fn move_right(&mut self, extend: bool) {
        if !extend && let Some((_, end)) = self.doc.selection() {
            self.move_horizontal(end, false);
            return;
        }
        let cursor = self.doc.cursor;
        let line = &self.doc.lines[cursor.line];
        let target = if cursor.col < line.len() {
            Pos {
                line: cursor.line,
                col: next_boundary(line, cursor.col),
            }
        } else if cursor.line + 1 < self.doc.lines.len() {
            Pos {
                line: cursor.line + 1,
                col: 0,
            }
        } else {
            cursor
        };
        self.move_horizontal(target, extend);
    }

    fn word_left(&self, from: Pos) -> Pos {
        let mut pos = from;
        loop {
            if pos.col == 0 {
                if pos.line == 0 {
                    return pos;
                }
                pos = Pos {
                    line: pos.line - 1,
                    col: self.doc.lines[pos.line - 1].len(),
                };
                continue;
            }
            let line = &self.doc.lines[pos.line];
            let previous = prev_boundary(line, pos.col);
            if class_of(&line[previous..pos.col]) == 0 {
                pos.col = previous;
            } else {
                break;
            }
        }
        let line = &self.doc.lines[pos.line];
        let first = prev_boundary(line, pos.col);
        let class = class_of(&line[first..pos.col]);
        while pos.col > 0 {
            let previous = prev_boundary(line, pos.col);
            if class_of(&line[previous..pos.col]) != class {
                break;
            }
            pos.col = previous;
        }
        pos
    }

    fn word_right(&self, from: Pos) -> Pos {
        let mut pos = from;
        loop {
            let line = &self.doc.lines[pos.line];
            if pos.col >= line.len() {
                if pos.line + 1 >= self.doc.lines.len() {
                    return pos;
                }
                pos = Pos {
                    line: pos.line + 1,
                    col: 0,
                };
                continue;
            }
            let next = next_boundary(line, pos.col);
            if class_of(&line[pos.col..next]) == 0 {
                pos.col = next;
            } else {
                break;
            }
        }
        let line = &self.doc.lines[pos.line];
        let class = class_of(&line[pos.col..next_boundary(line, pos.col)]);
        while pos.col < line.len() {
            let next = next_boundary(line, pos.col);
            if class_of(&line[pos.col..next]) != class {
                break;
            }
            pos.col = next;
        }
        pos
    }

    /// One word left.
    pub fn move_word_left(&mut self, extend: bool) {
        let target = self.word_left(self.doc.cursor);
        self.move_horizontal(target, extend);
    }

    /// One word right.
    pub fn move_word_right(&mut self, extend: bool) {
        let target = self.word_right(self.doc.cursor);
        self.move_horizontal(target, extend);
    }

    /// To the start of the line.
    pub fn move_line_start(&mut self, extend: bool) {
        let target = Pos {
            line: self.doc.cursor.line,
            col: 0,
        };
        self.move_horizontal(target, extend);
    }

    /// To the end of the line.
    pub fn move_line_end(&mut self, extend: bool) {
        let line = self.doc.cursor.line;
        self.move_horizontal(
            Pos {
                line,
                col: self.doc.lines[line].len(),
            },
            extend,
        );
    }

    /// To the start of the text.
    pub fn move_buffer_start(&mut self, extend: bool) {
        self.move_horizontal(Pos::default(), extend);
    }

    /// To the end of the text.
    pub fn move_buffer_end(&mut self, extend: bool) {
        let end = self.doc.end();
        self.move_horizontal(end, extend);
    }

    fn wrap_width(&self) -> usize {
        let width = self.view.width.load(Ordering::Relaxed);
        effective_width(if width == 0 { DEFAULT_WIDTH } else { width })
    }

    fn page_rows(&self) -> usize {
        match self.view.height.load(Ordering::Relaxed) {
            0 => DEFAULT_PAGE,
            height => height.saturating_sub(1).max(1),
        }
    }

    fn step_vertical(&mut self, up: bool, extend: bool) -> bool {
        let eff = self.wrap_width();
        let tab = self.doc.tab_width;
        let cursor = self.doc.cursor;
        let line = &self.doc.lines[cursor.line];
        let rows = soft_rows(line, eff, tab);
        let index = Content::row_index(&rows, cursor.col);
        let current = column_of(line, rows[index].start, cursor.col, tab);
        let goal = self.goal.unwrap_or(current);
        let (target_line, target_row) = if up {
            if index > 0 {
                (cursor.line, rows[index - 1].clone())
            } else if cursor.line > 0 {
                let above = soft_rows(&self.doc.lines[cursor.line - 1], eff, tab);
                (cursor.line - 1, above[above.len() - 1].clone())
            } else {
                return false;
            }
        } else if index + 1 < rows.len() {
            (cursor.line, rows[index + 1].clone())
        } else if cursor.line + 1 < self.doc.lines.len() {
            let below = soft_rows(&self.doc.lines[cursor.line + 1], eff, tab);
            (cursor.line + 1, below[0].clone())
        } else {
            return false;
        };
        let text = &self.doc.lines[target_line];
        let mut col = offset_at_column(text, target_row.clone(), goal, tab);
        if col >= target_row.end && target_row.end < text.len() {
            col = prev_boundary(text, target_row.end);
        }
        self.move_to(
            Pos {
                line: target_line,
                col,
            },
            extend,
        );
        self.goal = Some(goal);
        true
    }

    /// One visual row up, keeping the goal column. Returns false on the first row.
    pub fn move_up(&mut self, extend: bool) -> bool {
        self.step_vertical(true, extend)
    }

    /// One visual row down, keeping the goal column. Returns false on the last row.
    pub fn move_down(&mut self, extend: bool) -> bool {
        self.step_vertical(false, extend)
    }

    /// One page up; on the first page, to the start of the text.
    pub fn page_up(&mut self, extend: bool) {
        let mut moved = false;
        for _ in 0..self.page_rows() {
            if !self.step_vertical(true, extend) {
                break;
            }
            moved = true;
        }
        if !moved {
            self.move_buffer_start(extend);
        }
    }

    /// One page down; on the last page, to the end of the text.
    pub fn page_down(&mut self, extend: bool) {
        let mut moved = false;
        for _ in 0..self.page_rows() {
            if !self.step_vertical(false, extend) {
                break;
            }
            moved = true;
        }
        if !moved {
            self.move_buffer_end(extend);
        }
    }

    /// Moves the cursor to the cell `(col, row)` of the area as last drawn (a mouse click);
    /// with `extend`, selects from the old cursor (a drag).
    pub fn click(&mut self, col: usize, row: usize, extend: bool) {
        let eff = self.wrap_width();
        let tab = self.doc.tab_width;
        let wanted = self.view.top.load(Ordering::Relaxed) + row;
        let mut seen = 0usize;
        for (index, line) in self.doc.lines.iter().enumerate() {
            let rows = soft_rows(line, eff, tab);
            if wanted < seen + rows.len() {
                let range = rows[wanted - seen].clone();
                let mut offset = offset_at_column(line, range.clone(), col, tab);
                if offset >= range.end && range.end < line.len() {
                    offset = prev_boundary(line, range.end);
                }
                self.move_horizontal(
                    Pos {
                        line: index,
                        col: offset,
                    },
                    extend,
                );
                return;
            }
            seen += rows.len();
        }
        self.move_buffer_end(extend);
    }

    // ---- keys ----

    fn vertical_key(&mut self, up: bool, extend: bool) -> Outcome {
        if self.step_vertical(up, extend) {
            return Outcome::Handled;
        }
        match (up, extend) {
            (true, true) => {
                self.move_buffer_start(true);
                Outcome::Handled
            }
            (false, true) => {
                self.move_buffer_end(true);
                Outcome::Handled
            }
            (true, false) => Outcome::HistoryPrev,
            (false, false) => Outcome::HistoryNext,
        }
    }

    fn handle_char(&mut self, key: &KeyEvent, c: char) -> Outcome {
        let ctrl = key.mods.contains(Mods::CTRL);
        let alt = key.mods.contains(Mods::ALT);
        let shift = key.mods.contains(Mods::SHIFT) || c.is_uppercase();
        if ctrl && alt {
            return Outcome::Ignored;
        }
        if ctrl {
            return match c.to_ascii_lowercase() {
                'a' if shift => {
                    self.select_all();
                    Outcome::Handled
                }
                'a' => {
                    self.move_line_start(false);
                    Outcome::Handled
                }
                'e' => {
                    self.move_line_end(false);
                    Outcome::Handled
                }
                'b' => {
                    self.move_left(false);
                    Outcome::Handled
                }
                'f' => {
                    self.move_right(false);
                    Outcome::Handled
                }
                'p' => self.vertical_key(true, false),
                'n' => self.vertical_key(false, false),
                'd' if self.doc.is_empty() => Outcome::Ignored,
                'd' => done(self.delete_forward()),
                'h' => done(self.delete_backward()),
                'k' => done(self.kill_to_line_end()),
                'u' => done(self.kill_to_line_start()),
                'w' => done(self.delete_word_backward()),
                'y' => done(self.yank()),
                'x' if self.has_selection() => done(self.cut().is_some()),
                'z' if shift => done(self.redo()),
                'z' => done(self.undo()),
                'j' => done(self.insert_newline()),
                _ => Outcome::Ignored,
            };
        }
        if alt {
            return match c.to_ascii_lowercase() {
                'b' => {
                    self.move_word_left(false);
                    Outcome::Handled
                }
                'f' => {
                    self.move_word_right(false);
                    Outcome::Handled
                }
                'd' => done(self.delete_word_forward()),
                'y' => done(self.yank_pop()),
                '<' => {
                    self.move_buffer_start(false);
                    Outcome::Handled
                }
                '>' => {
                    self.move_buffer_end(false);
                    Outcome::Handled
                }
                _ => Outcome::Ignored,
            };
        }
        match key.text() {
            Some(typed) => done(self.insert_char(typed)),
            None => Outcome::Ignored,
        }
    }

    /// Applies a key press (see the module documentation for the bindings).
    pub fn handle(&mut self, key: &KeyEvent) -> Outcome {
        let shift = key.mods.contains(Mods::SHIFT);
        let word = key.mods.intersects(Mods::CTRL | Mods::ALT);
        if key.mods.contains(Mods::SUPER) {
            return Outcome::Ignored;
        }
        match key.code {
            KeyCode::Char(c) => self.handle_char(key, c),
            KeyCode::Enter if shift || key.mods.contains(Mods::ALT) => done(self.insert_newline()),
            KeyCode::Enter => Outcome::Submit,
            KeyCode::Backspace if word => done(self.delete_word_backward()),
            KeyCode::Backspace => done(self.delete_backward()),
            KeyCode::Delete if word => done(self.delete_word_forward()),
            KeyCode::Delete => done(self.delete_forward()),
            KeyCode::Left => {
                if word {
                    self.move_word_left(shift);
                } else {
                    self.move_left(shift);
                }
                Outcome::Handled
            }
            KeyCode::Right => {
                if word {
                    self.move_word_right(shift);
                } else {
                    self.move_right(shift);
                }
                Outcome::Handled
            }
            KeyCode::Up => self.vertical_key(true, shift),
            KeyCode::Down => self.vertical_key(false, shift),
            KeyCode::Home => {
                if key.mods.contains(Mods::CTRL) {
                    self.move_buffer_start(shift);
                } else {
                    self.move_line_start(shift);
                }
                Outcome::Handled
            }
            KeyCode::End => {
                if key.mods.contains(Mods::CTRL) {
                    self.move_buffer_end(shift);
                } else {
                    self.move_line_end(shift);
                }
                Outcome::Handled
            }
            KeyCode::PageUp => {
                self.page_up(shift);
                Outcome::Handled
            }
            KeyCode::PageDown => {
                self.page_down(shift);
                Outcome::Handled
            }
            KeyCode::Esc if self.has_selection() => {
                self.clear_selection();
                Outcome::Handled
            }
            _ => Outcome::Ignored,
        }
    }

    /// Applies a pasted text.
    pub fn handle_paste(&mut self, text: &str) -> Outcome {
        done(self.paste(text))
    }

    /// Applies a terminal event: keys and pastes; everything else is [`Outcome::Ignored`].
    pub fn handle_event(&mut self, event: &Event) -> Outcome {
        match event {
            Event::Key(key) => self.handle(key),
            Event::Paste(text) => self.handle_paste(text),
            _ => Outcome::Ignored,
        }
    }

    // ---- drawing ----

    /// Number of rows the text takes when wrapped for an area `width` columns wide.
    pub fn row_count(&self, width: usize) -> usize {
        self.doc.row_count(width)
    }

    /// The row count clamped to `min..=max`, for sizing the area (the TypeScript input pane uses
    /// 2 to 6 rows).
    pub fn desired_rows(&self, width: usize, min: u16, max: u16) -> u16 {
        let rows = self.row_count(width).min(usize::from(u16::MAX)) as u16;
        rows.clamp(min, max.max(min))
    }

    /// The cursor's `(column, row)` among the rows [`TextArea::lines_for_render`] returns.
    pub fn cursor_cell(&self, width: usize) -> (usize, usize) {
        self.doc.cursor_cell(width)
    }

    /// The soft-wrapped rows of the whole text for an area `width` columns wide: tabs expanded,
    /// the selection in the selection style, the placeholder while the text is empty.
    pub fn lines_for_render(&self, width: usize) -> Vec<Line> {
        self.doc.lines(width)
    }

    /// A node of `rows` rows (filling the width it is given) that draws the editor: it wraps at
    /// its width, scrolls to keep the cursor row visible and, when `focused`, shows the terminal
    /// cursor.
    pub fn node(&self, rows: u16, focused: bool) -> Node {
        let doc = self.doc.clone();
        let view = self.view.clone();
        Node::custom(move |canvas| {
            let (width, height) = (canvas.width(), canvas.height());
            view.width.store(width, Ordering::Relaxed);
            view.height.store(height, Ordering::Relaxed);
            if width == 0 || height == 0 {
                return;
            }
            canvas.fill(0, 0, width as i32, height as i32, doc.styles.text);
            let all = doc.lines(width);
            let (cursor_col, cursor_row) = doc.cursor_cell(width);
            let mut top = view.top.load(Ordering::Relaxed);
            if cursor_row < top {
                top = cursor_row;
            } else if cursor_row >= top + height {
                top = cursor_row + 1 - height;
            }
            top = top.min(all.len().saturating_sub(height));
            view.top.store(top, Ordering::Relaxed);
            for (y, line) in all.iter().skip(top).take(height).enumerate() {
                let mut x = 0i32;
                for span in &line.spans {
                    canvas.put(x, y as i32, &span.text, span.style);
                    x += span.width() as i32;
                }
            }
            if focused {
                canvas.set_cursor(cursor_col as i32, cursor_row as i32 - top as i32);
            }
        })
        .width(Size::Flex(1))
        .height(Size::Fixed(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{Attrs, Color};
    use crate::grid::Grid;
    use crate::layout::layout;
    use crate::node::Rect;
    use crate::paint::paint;

    fn k(c: char) -> KeyEvent {
        KeyEvent::plain(KeyCode::Char(c))
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::ctrl(c)
    }

    fn alt(c: char) -> KeyEvent {
        KeyEvent::alt(c)
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::plain(code)
    }

    fn shift(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, Mods::SHIFT)
    }

    fn with(code: KeyCode, mods: Mods) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    fn type_text(area: &mut TextArea, text: &str) {
        for c in text.chars() {
            if c == '\n' {
                area.handle(&shift(KeyCode::Enter));
            } else {
                area.handle(&k(c));
            }
        }
    }

    fn at(area: &TextArea) -> (usize, usize) {
        (area.cursor().line, area.cursor().col)
    }

    fn rows(area: &TextArea, width: usize) -> Vec<String> {
        area.lines_for_render(width)
            .iter()
            .map(Line::text)
            .collect()
    }

    const FAMILY: &str = "\u{1f468}\u{200d}\u{1f469}";

    #[test]
    fn typing_builds_lines_and_enter_submits() {
        let mut area = TextArea::new();
        assert_eq!(area.handle(&k('a')), Outcome::Changed);
        type_text(&mut area, "b\ncd");
        assert_eq!(area.text(), "ab\ncd");
        assert_eq!(at(&area), (1, 2));
        assert_eq!(area.handle(&key(KeyCode::Enter)), Outcome::Submit);
        assert_eq!(area.text(), "ab\ncd");
        assert_eq!(
            area.handle(&with(KeyCode::Enter, Mods::ALT)),
            Outcome::Changed
        );
        assert_eq!(area.handle(&ctrl('j')), Outcome::Changed);
        assert_eq!(area.text(), "ab\ncd\n\n");
        assert_eq!(area.line_count(), 4);
    }

    #[test]
    fn motions_and_deletions_work_on_whole_graphemes() {
        let text = format!("e\u{301}x\u{4f60}{FAMILY}z");
        let mut area = TextArea::with_text(&text);
        let mut stops = Vec::new();
        for _ in 0..5 {
            area.handle(&key(KeyCode::Left));
            stops.push(area.cursor().col);
        }
        assert_eq!(stops, vec![18, 7, 4, 3, 0]);
        area.handle(&key(KeyCode::Left));
        assert_eq!(at(&area), (0, 0));
        for _ in 0..5 {
            area.handle(&key(KeyCode::Right));
        }
        assert_eq!(area.cursor().col, 18 + 1);
        area.handle(&key(KeyCode::Backspace));
        area.handle(&key(KeyCode::Backspace));
        assert_eq!(area.text(), "e\u{301}x\u{4f60}");
        area.handle(&key(KeyCode::Home));
        area.handle(&key(KeyCode::Delete));
        assert_eq!(area.text(), "x\u{4f60}");
        assert_eq!(area.cursor_offset(), 0);
    }

    #[test]
    fn backspace_and_delete_cross_line_breaks() {
        let mut area = TextArea::with_text("ab\ncd");
        area.set_cursor(Pos { line: 1, col: 0 });
        assert_eq!(area.handle(&key(KeyCode::Backspace)), Outcome::Changed);
        assert_eq!(area.text(), "abcd");
        assert_eq!(at(&area), (0, 2));
        area.set_cursor(Pos::default());
        assert_eq!(area.handle(&key(KeyCode::Backspace)), Outcome::Handled);
        let mut area = TextArea::with_text("ab\ncd");
        area.set_cursor(Pos { line: 0, col: 2 });
        assert_eq!(area.handle(&key(KeyCode::Delete)), Outcome::Changed);
        assert_eq!(area.text(), "abcd");
        area.move_buffer_end(false);
        assert_eq!(area.handle(&key(KeyCode::Delete)), Outcome::Handled);
    }

    #[test]
    fn word_motions_cross_lines_and_classes() {
        let mut area = TextArea::with_text("foo bar_baz  qux.quux\nnext line");
        area.move_buffer_start(false);
        let mut right = Vec::new();
        for _ in 0..9 {
            area.handle(&with(KeyCode::Right, Mods::CTRL));
            right.push(at(&area));
        }
        assert_eq!(
            right,
            vec![
                (0, 3),
                (0, 11),
                (0, 16),
                (0, 17),
                (0, 21),
                (1, 4),
                (1, 9),
                (1, 9),
                (1, 9)
            ]
        );
        let mut left = Vec::new();
        for _ in 0..8 {
            area.handle(&with(KeyCode::Left, Mods::ALT));
            left.push(at(&area));
        }
        assert_eq!(
            left,
            vec![
                (1, 5),
                (1, 0),
                (0, 17),
                (0, 16),
                (0, 13),
                (0, 4),
                (0, 0),
                (0, 0)
            ]
        );
        area.handle(&alt('f'));
        assert_eq!(at(&area), (0, 3));
        area.handle(&alt('b'));
        assert_eq!(at(&area), (0, 0));
    }

    #[test]
    fn line_and_buffer_motions() {
        let mut area = TextArea::with_text("one\ntwo three\nx");
        area.set_cursor(Pos { line: 1, col: 4 });
        area.handle(&key(KeyCode::Home));
        assert_eq!(at(&area), (1, 0));
        area.handle(&key(KeyCode::End));
        assert_eq!(at(&area), (1, 9));
        area.handle(&ctrl('a'));
        assert_eq!(at(&area), (1, 0));
        area.handle(&ctrl('e'));
        assert_eq!(at(&area), (1, 9));
        area.handle(&with(KeyCode::Home, Mods::CTRL));
        assert_eq!(at(&area), (0, 0));
        area.handle(&with(KeyCode::End, Mods::CTRL));
        assert_eq!(at(&area), (2, 1));
        area.handle(&alt('<'));
        assert_eq!(at(&area), (0, 0));
        area.handle(&alt('>'));
        assert_eq!(at(&area), (2, 1));
        area.handle(&ctrl('b'));
        area.handle(&ctrl('f'));
        assert_eq!(at(&area), (2, 1));
    }

    #[test]
    fn vertical_motion_keeps_the_goal_column_and_reports_the_edges() {
        let mut area = TextArea::with_text("hello world\nab\nhello world");
        area.set_view_size(80, 5);
        area.set_cursor(Pos { line: 0, col: 8 });
        assert_eq!(area.handle(&key(KeyCode::Down)), Outcome::Handled);
        assert_eq!(at(&area), (1, 2));
        assert_eq!(area.handle(&key(KeyCode::Down)), Outcome::Handled);
        assert_eq!(at(&area), (2, 8));
        assert_eq!(area.handle(&key(KeyCode::Down)), Outcome::HistoryNext);
        assert_eq!(at(&area), (2, 8));
        area.handle(&ctrl('p'));
        area.handle(&ctrl('p'));
        assert_eq!(at(&area), (0, 8));
        assert_eq!(area.handle(&key(KeyCode::Up)), Outcome::HistoryPrev);
        assert_eq!(area.handle(&shift(KeyCode::Up)), Outcome::Handled);
        assert_eq!(at(&area), (0, 0));
        assert_eq!(area.selected_text().as_deref(), Some("hello wo"));
    }

    #[test]
    fn vertical_motion_by_display_columns_of_wide_text() {
        let mut area = TextArea::with_text("\u{4f60}\u{597d}\u{4e16}\u{754c}\nabcdefgh");
        area.set_view_size(80, 5);
        area.set_cursor(Pos { line: 0, col: 6 });
        area.move_down(false);
        assert_eq!(at(&area), (1, 4));
        area.set_cursor(Pos { line: 1, col: 5 });
        area.move_up(false);
        assert_eq!(
            at(&area),
            (0, 6),
            "column 5 falls inside the third character: rounds down"
        );
    }

    #[test]
    fn vertical_motion_follows_soft_wrapped_rows() {
        let mut area = TextArea::with_text("aaaa bbbb cccc");
        area.set_view_size(8, 4);
        assert_eq!(soft_rows(&area.text(), 7, 4), vec![0..5, 5..10, 10..14]);
        area.set_cursor(Pos { line: 0, col: 12 });
        assert!(area.move_up(false));
        assert_eq!(at(&area), (0, 7));
        assert!(area.move_up(false));
        assert_eq!(at(&area), (0, 2));
        assert!(!area.move_up(false));
        assert!(area.move_down(false));
        assert!(area.move_down(false));
        assert_eq!(at(&area), (0, 12));
        assert!(!area.move_down(false));
        area.set_cursor(Pos { line: 0, col: 9 });
        area.move_up(false);
        assert_eq!(
            at(&area),
            (0, 4),
            "the cursor stays on the row: never at the row end"
        );
    }

    #[test]
    fn pages_move_by_the_view_height() {
        let text: Vec<String> = (0..20).map(|i| format!("line {i}")).collect();
        let mut area = TextArea::with_text(&text.join("\n"));
        area.set_view_size(40, 5);
        area.set_cursor(Pos::default());
        area.handle(&key(KeyCode::PageDown));
        assert_eq!(at(&area), (4, 0));
        area.handle(&key(KeyCode::PageDown));
        assert_eq!(at(&area), (8, 0));
        area.handle(&key(KeyCode::PageUp));
        assert_eq!(at(&area), (4, 0));
        area.handle(&shift(KeyCode::PageDown));
        assert_eq!(
            area.selected_text().as_deref(),
            Some("line 4\nline 5\nline 6\nline 7\n")
        );
        area.move_buffer_start(false);
        area.handle(&key(KeyCode::PageUp));
        assert_eq!(at(&area), (0, 0));
    }

    #[test]
    fn selection_extends_collapses_and_is_replaced_by_typing() {
        let mut area = TextArea::with_text("hello world");
        for _ in 0..5 {
            area.handle(&shift(KeyCode::Left));
        }
        assert_eq!(area.selected_text().as_deref(), Some("world"));
        assert_eq!(area.handle(&key(KeyCode::Left)), Outcome::Handled);
        assert!(!area.has_selection());
        assert_eq!(at(&area), (0, 6));
        for _ in 0..3 {
            area.handle(&shift(KeyCode::Right));
        }
        area.handle(&key(KeyCode::Right));
        assert_eq!(at(&area), (0, 9));
        area.handle(&shift(KeyCode::Home));
        assert_eq!(area.selected_text().as_deref(), Some("hello wor"));
        assert_eq!(area.handle(&k('X')), Outcome::Changed);
        assert_eq!(area.text(), "Xld");
        assert!(area.undo());
        assert_eq!(area.text(), "hello world");
        assert_eq!(area.selected_text().as_deref(), Some("hello wor"));
        assert_eq!(area.handle(&key(KeyCode::Esc)), Outcome::Handled);
        assert_eq!(area.handle(&key(KeyCode::Esc)), Outcome::Ignored);
    }

    #[test]
    fn select_all_cut_and_yank() {
        let mut area = TextArea::with_text("one\ntwo");
        assert_eq!(
            area.handle(&with(KeyCode::Char('A'), Mods::CTRL)),
            Outcome::Handled
        );
        assert_eq!(area.selected_text().as_deref(), Some("one\ntwo"));
        assert_eq!(area.handle(&ctrl('x')), Outcome::Changed);
        assert!(area.is_empty());
        assert_eq!(
            area.handle(&ctrl('x')),
            Outcome::Ignored,
            "nothing selected"
        );
        assert_eq!(area.handle(&ctrl('y')), Outcome::Changed);
        assert_eq!(area.text(), "one\ntwo");
        area.select_all();
        area.handle(&key(KeyCode::Backspace));
        assert_eq!(area.text(), "");
        assert_eq!(
            area.handle(&ctrl('d')),
            Outcome::Ignored,
            "Ctrl+D on an empty text is the caller's"
        );
    }

    #[test]
    fn kills_append_and_yank_pop_cycles_the_ring() {
        let mut area = TextArea::with_text("one two three");
        area.handle(&ctrl('w'));
        assert_eq!(area.text(), "one two ");
        area.handle(&ctrl('w'));
        assert_eq!(area.text(), "one ");
        area.handle(&ctrl('y'));
        assert_eq!(
            area.text(),
            "one two three",
            "backward kills prepend to one entry"
        );
        area.set_cursor(Pos { line: 0, col: 3 });
        area.handle(&ctrl('k'));
        assert_eq!(area.text(), "one");
        area.handle(&k('!'));
        area.handle(&ctrl('a'));
        area.handle(&ctrl('k'));
        assert_eq!(area.text(), "");
        area.handle(&ctrl('y'));
        assert_eq!(area.text(), "one!");
        area.handle(&alt('y'));
        assert_eq!(area.text(), " two three");
        area.handle(&alt('y'));
        assert_eq!(
            area.text(),
            "two three",
            "the ring has three entries and wraps around"
        );
        area.set_cursor(Pos { line: 0, col: 0 });
        assert_eq!(
            area.handle(&alt('y')),
            Outcome::Handled,
            "only right after a yank"
        );
    }

    #[test]
    fn line_kills_take_the_line_break_at_the_edge() {
        let mut area = TextArea::with_text("ab\ncd");
        area.set_cursor(Pos { line: 0, col: 2 });
        area.handle(&ctrl('k'));
        assert_eq!(area.text(), "abcd");
        area.handle(&ctrl('u'));
        assert_eq!(area.text(), "cd");
        assert_eq!(at(&area), (0, 0));
        assert_eq!(area.handle(&ctrl('u')), Outcome::Handled);
        area.move_buffer_end(false);
        assert_eq!(area.handle(&ctrl('k')), Outcome::Handled);
        let mut area = TextArea::with_text("ab\ncd");
        area.set_cursor(Pos { line: 1, col: 0 });
        area.handle(&ctrl('u'));
        assert_eq!(area.text(), "abcd");
    }

    #[test]
    fn typing_runs_are_one_undo_step_split_at_whitespace() {
        let mut area = TextArea::new();
        type_text(&mut area, "hello world");
        assert!(area.undo());
        assert_eq!(area.text(), "hello");
        assert!(area.undo());
        assert_eq!(area.text(), "");
        assert!(!area.undo());
        assert!(area.redo());
        assert_eq!(area.text(), "hello");
        assert!(area.redo());
        assert_eq!(area.text(), "hello world");
        assert_eq!(at(&area), (0, 11));
        assert!(!area.redo());
        area.undo();
        type_text(&mut area, "!");
        assert!(!area.redo(), "a new edit drops the redo history");
    }

    #[test]
    fn backspace_and_delete_runs_are_one_step() {
        let mut area = TextArea::with_text("abcdef");
        for _ in 0..3 {
            area.handle(&key(KeyCode::Backspace));
        }
        assert_eq!(area.text(), "abc");
        assert!(area.undo());
        assert_eq!(area.text(), "abcdef");
        assert_eq!(at(&area), (0, 6));
        assert!(area.redo());
        assert_eq!(area.text(), "abc");
        area.set_cursor(Pos::default());
        for _ in 0..2 {
            area.handle(&key(KeyCode::Delete));
        }
        assert_eq!(area.text(), "c");
        assert!(area.undo());
        assert_eq!(area.text(), "abc");
        assert_eq!(at(&area), (0, 0));
    }

    #[test]
    fn movement_ends_a_typing_run() {
        let mut area = TextArea::new();
        type_text(&mut area, "ab");
        area.handle(&key(KeyCode::Left));
        type_text(&mut area, "X");
        type_text(&mut area, "Y");
        assert_eq!(area.text(), "aXYb");
        area.undo();
        assert_eq!(area.text(), "ab");
        area.undo();
        assert_eq!(area.text(), "");
    }

    #[test]
    fn paste_normalises_and_is_one_undo_step() {
        let mut area = TextArea::with_text("start");
        let event = Event::Paste("a\r\nb\rc\u{1b}[0m\u{7}\td".to_string());
        assert_eq!(area.handle_event(&event), Outcome::Changed);
        assert_eq!(area.text(), "starta\nb\nc[0m\td");
        assert_eq!(at(&area), (2, 6));
        assert!(area.undo());
        assert_eq!(area.text(), "start");
        assert_eq!(area.handle_event(&Event::Resize(80, 24)), Outcome::Ignored);
        assert_eq!(area.handle_paste(""), Outcome::Handled);
        area.select_all();
        area.handle_paste("x\ny");
        assert_eq!(area.text(), "x\ny");
        assert!(area.undo());
        assert_eq!(area.text(), "start");
    }

    #[test]
    fn keys_the_editor_does_not_own_are_ignored() {
        let mut area = TextArea::with_text("x");
        for event in [
            key(KeyCode::Tab),
            key(KeyCode::BackTab),
            key(KeyCode::F(5)),
            key(KeyCode::Insert),
            with(KeyCode::Char('c'), Mods::CTRL),
            with(KeyCode::Char('q'), Mods::SUPER),
            with(KeyCode::Char('a'), Mods::CTRL | Mods::ALT),
            key(KeyCode::Esc),
        ] {
            assert_eq!(area.handle(&event), Outcome::Ignored, "{event:?}");
        }
        assert_eq!(area.text(), "x");
        assert!(!area.insert_char('\u{7}'));
        assert!(area.insert_char('\t'));
        assert_eq!(area.text(), "x\t");
    }

    #[test]
    fn cursor_offset_round_trips() {
        let mut area = TextArea::with_text("ab\n\u{4f60}\u{597d}\nz");
        for offset in [0usize, 2, 3, 6, 9, 10, 11] {
            area.set_cursor_offset(offset);
            assert_eq!(area.cursor_offset(), offset);
        }
        area.set_cursor_offset(999);
        assert_eq!(at(&area), (2, 1));
        area.set_cursor(Pos { line: 1, col: 4 });
        assert_eq!(
            at(&area),
            (1, 3),
            "an offset inside a cluster moves back to its start"
        );
        area.set_cursor(Pos { line: 9, col: 9 });
        assert_eq!(at(&area), (2, 1));
    }

    #[test]
    fn render_rows_soft_wrap_expand_tabs_and_style_the_selection() {
        let mut area = TextArea::with_text("aaaa bbbb cccc");
        assert_eq!(rows(&area, 8), vec!["aaaa ", "bbbb ", "cccc"]);
        assert_eq!(area.cursor_cell(8), (4, 2));
        assert_eq!(area.row_count(8), 3);
        assert_eq!(area.row_count(40), 1);
        area.set_cursor(Pos { line: 0, col: 5 });
        area.handle(&shift(KeyCode::Right));
        area.handle(&shift(KeyCode::Right));
        let lines = area.lines_for_render(8);
        assert_eq!(lines[1].spans.len(), 2);
        assert_eq!(lines[1].spans[0], Span::new("bb", Style::new().reverse()));
        assert_eq!(lines[1].spans[1], Span::plain("bb "));
        let tabbed = TextArea::with_text("a\tb");
        assert_eq!(rows(&tabbed, 20), vec!["a   b"]);
        assert_eq!(tabbed.cursor_cell(20), (5, 0));
        assert_eq!(
            TextArea::with_text("a\tb")
                .with_tab_width(8)
                .cursor_cell(20),
            (9, 0)
        );
        let wide = TextArea::with_text("\u{4f60}\u{597d}\u{4e16}\u{754c}");
        assert_eq!(rows(&wide, 6), vec!["\u{4f60}\u{597d}", "\u{4e16}\u{754c}"]);
        assert_eq!(wide.cursor_cell(6), (4, 1));
    }

    #[test]
    fn a_selected_line_break_shows_as_a_highlighted_cell() {
        let mut area = TextArea::with_text("ab\ncd");
        area.set_cursor(Pos { line: 0, col: 1 });
        area.handle(&shift(KeyCode::Down));
        let lines = area.lines_for_render(10);
        let sel = Style::new().reverse();
        assert_eq!(
            lines[0].spans,
            vec![Span::plain("a"), Span::new("b", sel), Span::new(" ", sel)]
        );
        assert_eq!(lines[1].spans, vec![Span::new("c", sel), Span::plain("d")]);
        let mut blank = TextArea::with_text("\n");
        blank.move_buffer_start(false);
        blank.handle(&shift(KeyCode::Down));
        assert_eq!(
            blank.lines_for_render(5)[0].spans,
            vec![Span::new(" ", sel)]
        );
    }

    #[test]
    fn placeholder_shows_while_empty() {
        let area = TextArea::new().with_placeholder("Type a message");
        let lines = area.lines_for_render(8);
        assert_eq!(
            lines.iter().map(Line::text).collect::<Vec<_>>(),
            vec!["Type a", "message"]
        );
        assert_eq!(lines[0].spans[0].style, Style::new().dim());
        assert_eq!(area.cursor_cell(8), (0, 0));
        assert_eq!(area.row_count(8), 1);
        let filled = TextArea::with_text("x").with_placeholder("Type a message");
        assert_eq!(rows(&filled, 8), vec!["x"]);
    }

    #[test]
    fn desired_rows_clamps_like_the_prompt_pane() {
        let mut area = TextArea::new();
        assert_eq!(area.desired_rows(20, 2, 6), 2);
        area.set_text("a\nb\nc\nd");
        assert_eq!(area.desired_rows(20, 2, 6), 4);
        area.set_text(&"word ".repeat(100));
        assert_eq!(area.desired_rows(20, 2, 6), 6);
    }

    fn render(area: &TextArea, cols: u16, rows: u16, focused: bool) -> Grid {
        let mut grid = Grid::new(cols, rows);
        let root = Node::row(vec![area.node(rows, focused)]);
        paint(&layout(&root, Rect::from_size(cols, rows)), &mut grid);
        grid
    }

    #[test]
    fn the_node_paints_wrapped_text_and_the_cursor() {
        let area = TextArea::with_text("hello world foo");
        let grid = render(&area, 10, 3, true);
        assert_eq!(grid.text_lines(), vec!["hello", "world foo", ""]);
        assert_eq!(grid.cursor(), Some((9, 1)));
        assert_eq!(render(&area, 10, 3, false).cursor(), None);
        assert_eq!(area.view.width.load(Ordering::Relaxed), 10);
        assert_eq!(area.view.height.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn the_node_scrolls_to_keep_the_cursor_row_visible() {
        let text: Vec<String> = (0..6).map(|i| format!("line{i}")).collect();
        let mut area = TextArea::with_text(&text.join("\n"));
        let grid = render(&area, 12, 3, true);
        assert_eq!(grid.text_lines(), vec!["line3", "line4", "line5"]);
        assert_eq!(grid.cursor(), Some((5, 2)));
        area.set_cursor(Pos::default());
        let grid = render(&area, 12, 3, true);
        assert_eq!(grid.text_lines(), vec!["line0", "line1", "line2"]);
        assert_eq!(grid.cursor(), Some((0, 0)));
        area.set_cursor(Pos { line: 4, col: 2 });
        let grid = render(&area, 12, 3, true);
        assert_eq!(grid.text_lines(), vec!["line2", "line3", "line4"]);
        assert_eq!(grid.cursor(), Some((2, 2)));
    }

    #[test]
    fn the_node_uses_its_styles_and_shows_the_placeholder() {
        let styles = TextAreaStyles {
            text: Style::new().bg(Color::Indexed(4)),
            selection: Style::new().reverse(),
            placeholder: Style::new().dim(),
        };
        let area = TextArea::new().with_styles(styles).with_placeholder("hint");
        let grid = render(&area, 8, 2, true);
        assert_eq!(grid.text_lines(), vec!["hint", ""]);
        assert!(
            grid.cell(0, 0)
                .is_some_and(|c| c.style.attrs.contains(Attrs::DIM))
        );
        assert_eq!(grid.cell(7, 1).map(|c| c.style.bg), Some(Color::Indexed(4)));
        assert_eq!(grid.cursor(), Some((0, 0)));
    }

    #[test]
    fn click_places_the_cursor_by_cell() {
        let mut area = TextArea::with_text("hello world foo\nsecond");
        let _ = render(&area, 10, 3, true);
        area.click(2, 0, false);
        assert_eq!(at(&area), (0, 2));
        area.click(3, 1, false);
        assert_eq!(at(&area), (0, 9), "row 1 starts at world: column 3 is 'l'");
        area.click(30, 2, false);
        assert_eq!(at(&area), (1, 6));
        area.click(1, 0, true);
        assert!(area.has_selection());
        area.click(0, 99, false);
        assert_eq!(at(&area), (1, 6));
    }

    #[test]
    fn clone_does_not_share_the_view() {
        let area = TextArea::with_text("x");
        let copy = area.clone();
        let _ = render(&area, 9, 2, true);
        assert_eq!(copy.view.width.load(Ordering::Relaxed), 0);
        assert_eq!(area.view.width.load(Ordering::Relaxed), 9);
        assert_eq!(copy.text(), "x");
    }

    #[test]
    fn a_long_scripted_session() {
        let mut t = TextArea::new();
        t.set_view_size(80, 6);
        type_text(&mut t, "fn main() {\n    println!(\"hi\");\n}");
        assert_eq!(t.text(), "fn main() {\n    println!(\"hi\");\n}");
        assert_eq!(at(&t), (2, 1));

        t.handle(&key(KeyCode::Up));
        assert_eq!(at(&t), (1, 1));
        t.handle(&key(KeyCode::Home));
        t.handle(&with(KeyCode::Right, Mods::CTRL));
        assert_eq!(at(&t), (1, 11));

        assert_eq!(t.handle(&alt('d')), Outcome::Changed);
        assert_eq!(
            t.lines()[1],
            "    printlnhi\");",
            "a run of punctuation is one word"
        );
        assert_eq!(t.handle(&ctrl('z')), Outcome::Changed);
        assert_eq!(t.lines()[1], "    println!(\"hi\");");
        assert_eq!(at(&t), (1, 11));
        t.handle(&with(KeyCode::Char('Z'), Mods::CTRL));
        assert_eq!(t.lines()[1], "    printlnhi\");");
        t.handle(&ctrl('y'));
        assert_eq!(t.lines()[1], "    println!(\"hi\");");
        assert_eq!(at(&t), (1, 14));

        t.handle(&key(KeyCode::End));
        t.handle(&shift(KeyCode::Home));
        assert_eq!(t.selected_text().as_deref(), Some("    println!(\"hi\");"));
        t.handle(&key(KeyCode::Backspace));
        assert_eq!(t.text(), "fn main() {\n\n}");
        type_text(&mut t, "    run();");
        assert_eq!(t.text(), "fn main() {\n    run();\n}");

        t.handle(&with(KeyCode::Home, Mods::CTRL));
        t.handle(&ctrl('k'));
        assert_eq!(t.text(), "\n    run();\n}");
        t.handle(&ctrl('k'));
        assert_eq!(t.text(), "    run();\n}");
        t.handle(&ctrl('y'));
        assert_eq!(t.text(), "fn main() {\n    run();\n}");
        assert_eq!(at(&t), (1, 0));

        t.handle(&ctrl('z'));
        assert_eq!(t.text(), "    run();\n}");
        t.handle(&ctrl('z'));
        assert_eq!(t.text(), "\n    run();\n}");
        t.handle(&ctrl('z'));
        assert_eq!(t.text(), "fn main() {\n    run();\n}");
        t.handle(&with(KeyCode::Char('Z'), Mods::CTRL));
        assert_eq!(t.text(), "\n    run();\n}");
        t.handle(&ctrl('z'));

        t.set_cursor(Pos { line: 1, col: 10 });
        assert_eq!(t.handle_paste("\n// pasted\r\nx"), Outcome::Changed);
        assert_eq!(t.text(), "fn main() {\n    run();\n// pasted\nx\n}");
        assert_eq!(at(&t), (3, 1));
        t.handle(&key(KeyCode::Up));
        t.handle(&key(KeyCode::Up));
        assert_eq!(at(&t), (1, 1));
        t.handle(&with(KeyCode::Delete, Mods::CTRL));
        assert_eq!(t.lines()[1], " ();");
        t.handle(&with(KeyCode::Backspace, Mods::ALT));
        assert_eq!(
            t.text(),
            "fn main() ();\n// pasted\nx\n}",
            "the word back crosses the line break"
        );
        assert_eq!(at(&t), (0, 10));
        while t.undo() {}
        assert_eq!(t.text(), "");
        while t.redo() {}
        assert_eq!(t.text(), "fn main() ();\n// pasted\nx\n}");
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

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn check_invariants(area: &TextArea) {
        assert!(!area.doc.lines.is_empty());
        for line in &area.doc.lines {
            assert!(!line.contains('\n'));
        }
        let cursor = area.cursor();
        assert!(cursor.line < area.doc.lines.len());
        let line = &area.doc.lines[cursor.line];
        assert!(cursor.col <= line.len());
        assert_eq!(
            floor_grapheme_boundary(line, cursor.col),
            cursor.col,
            "{line:?}"
        );
        if let Some(anchor) = area.doc.anchor {
            assert!(anchor.line < area.doc.lines.len());
            let line = &area.doc.lines[anchor.line];
            assert_eq!(floor_grapheme_boundary(line, anchor.col), anchor.col);
        }
        assert!(area.cursor_offset() <= area.text().len());
    }

    #[test]
    fn random_sessions_keep_the_invariants_and_undo_back_to_empty() {
        let alphabet = [
            'a',
            'b',
            ' ',
            'e',
            '\u{301}',
            '\u{4f60}',
            '\u{1f468}',
            '\u{200d}',
            '.',
            '\t',
        ];
        for seed in 1..=12u64 {
            let mut rng = Lcg(seed.wrapping_mul(0x9e3779b97f4a7c15));
            let mut area = TextArea::new();
            area.set_view_size(10, 4);
            for _ in 0..300 {
                match rng.below(26) {
                    0..=5 => {
                        let c = alphabet[rng.below(alphabet.len() as u64) as usize];
                        area.handle(&k(c));
                    }
                    6 => {
                        area.handle(&shift(KeyCode::Enter));
                    }
                    7 => {
                        area.handle(&key(KeyCode::Backspace));
                    }
                    8 => {
                        area.handle(&key(KeyCode::Delete));
                    }
                    9 => {
                        area.handle(&key(KeyCode::Left));
                    }
                    10 => {
                        area.handle(&key(KeyCode::Right));
                    }
                    11 => {
                        area.handle(&key(KeyCode::Up));
                    }
                    12 => {
                        area.handle(&key(KeyCode::Down));
                    }
                    13 => {
                        area.handle(&shift(KeyCode::Left));
                    }
                    14 => {
                        area.handle(&with(KeyCode::Right, Mods::CTRL | Mods::SHIFT));
                    }
                    15 => {
                        area.handle(&ctrl('k'));
                    }
                    16 => {
                        area.handle(&ctrl('u'));
                    }
                    17 => {
                        area.handle(&ctrl('w'));
                    }
                    18 => {
                        area.handle(&ctrl('y'));
                    }
                    19 => {
                        area.handle(&alt('y'));
                    }
                    20 => {
                        area.handle(&ctrl('x'));
                    }
                    21 => {
                        area.handle_paste("p\nq\u{4f60}\r\nr");
                    }
                    22 => {
                        area.handle(&ctrl('z'));
                    }
                    23 => {
                        area.handle(&with(KeyCode::Char('Z'), Mods::CTRL));
                    }
                    24 => {
                        area.handle(&key(KeyCode::Home));
                    }
                    _ => {
                        area.handle(&key(KeyCode::PageDown));
                    }
                }
                check_invariants(&area);
            }
            // Edits undone during the session and not redone would be redone after the walk back.
            while area.redo() {
                check_invariants(&area);
            }
            let final_text = area.text();
            while area.undo() {
                check_invariants(&area);
            }
            assert_eq!(area.text(), "", "seed {seed}: undo back to the start");
            while area.redo() {
                check_invariants(&area);
            }
            assert_eq!(area.text(), final_text, "seed {seed}: redo forward again");
        }
    }

    /// The interface hands its editor to another thread: the area must be able to go there.
    #[test]
    fn the_area_can_be_sent_to_another_thread() {
        fn sent<T: Send>() {}
        sent::<TextArea>();
    }
}
