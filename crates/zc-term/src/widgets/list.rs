//! A selectable list with filtering and wrap-around: the widget behind the slash-command,
//! model, mode and effort pickers of the TypeScript TUI.
//!
//! The state is a plain struct. Items have a label, an optional right-aligned detail and an
//! enabled flag. A filter keeps the items that match every whitespace-separated term of the
//! query (case-insensitive: a prefix of the label ranks first, then a substring, then a
//! subsequence, then a substring of the detail); the matched characters of the label are
//! highlighted. The selection skips disabled items and wraps around at both ends (switchable).
//!
//! Drawing: [`ListState::node`] gives a node whose painter shows the window of rows that keeps
//! the selection visible; the window and its height are remembered in a small shared cell, which
//! is how page keys know the page size after the first frame.

use std::cell::Cell;
use std::rc::Rc;

use crate::cell::Style;
use crate::event::{KeyCode, KeyEvent, Mods};
use crate::node::{Node, Size};
use crate::theme::{Role, Theme};
use crate::width::str_width;
use crate::wrap::{Line, Span, truncate_with_ellipsis};

/// One entry of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// The main text; the filter matches against it first.
    pub label: String,
    /// Secondary text shown muted at the right edge (also searched by the filter).
    pub detail: String,
    /// False for entries that are shown but cannot be selected.
    pub enabled: bool,
}

impl ListItem {
    /// An enabled item without detail.
    pub fn new(label: impl Into<String>) -> ListItem {
        ListItem {
            label: label.into(),
            detail: String::new(),
            enabled: true,
        }
    }

    /// Sets the detail text.
    pub fn detail(mut self, detail: impl Into<String>) -> ListItem {
        self.detail = detail.into();
        self
    }

    /// Marks the item as not selectable.
    pub fn disabled(mut self) -> ListItem {
        self.enabled = false;
        self
    }
}

/// What a key did to the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListOutcome {
    /// The key is not for the list.
    Ignored,
    /// The selection moved (or the key was a movement key that could not move).
    Moved,
    /// The filter text changed.
    Filtered,
    /// Enter on an enabled item: the index of that item in [`ListState::items`].
    Accept(usize),
    /// Escape with nothing left to clear.
    Cancel,
}

/// The styles a list is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListStyles {
    /// Rows that are not selected.
    pub normal: Style,
    /// The selected row (the whole row width).
    pub selected: Style,
    /// Characters of the label that the filter matched (laid over the row style).
    pub matched: Style,
    /// The detail text.
    pub detail: Style,
    /// Disabled items.
    pub disabled: Style,
    /// The text shown when nothing matches.
    pub empty: Style,
}

impl Default for ListStyles {
    fn default() -> Self {
        ListStyles {
            normal: Style::new(),
            selected: Style::new().reverse(),
            matched: Style::new().bold(),
            detail: Style::new().dim(),
            disabled: Style::new().dim(),
            empty: Style::new().dim(),
        }
    }
}

impl ListStyles {
    /// The styles of the built-in themes: selection colours for the selected row, the accent
    /// colour for matches, muted text for details.
    pub fn from_theme(theme: &Theme) -> ListStyles {
        ListStyles {
            normal: theme.style(Role::Text),
            selected: theme.style(Role::Selection),
            matched: theme.style(Role::Accent).bold(),
            detail: theme.style(Role::TextMuted),
            disabled: theme.style(Role::TextMuted).dim(),
            empty: theme.style(Role::TextMuted),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RowData {
    item: usize,
    label: String,
    detail: String,
    enabled: bool,
    /// Character positions of the label matched by the filter.
    matched: Vec<usize>,
}

#[derive(Debug, Default)]
struct View {
    top: Cell<usize>,
    height: Cell<usize>,
}

/// Everything the painter needs, without the item list.
#[derive(Clone)]
struct RenderData {
    rows: Rc<Vec<RowData>>,
    selected: usize,
    empty_text: String,
    styles: ListStyles,
}

/// The state of a selectable, filterable list.
#[derive(Debug)]
pub struct ListState {
    items: Vec<ListItem>,
    filter: String,
    rows: Rc<Vec<RowData>>,
    selected: usize,
    wrap_around: bool,
    filterable: bool,
    empty_text: String,
    styles: ListStyles,
    view: Rc<View>,
}

impl Clone for ListState {
    fn clone(&self) -> Self {
        ListState {
            items: self.items.clone(),
            filter: self.filter.clone(),
            rows: self.rows.clone(),
            selected: self.selected,
            wrap_around: self.wrap_around,
            filterable: self.filterable,
            empty_text: self.empty_text.clone(),
            styles: self.styles,
            view: Rc::new(View {
                top: Cell::new(self.view.top.get()),
                height: Cell::new(self.view.height.get()),
            }),
        }
    }
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn find_substring(haystack: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .find(|&start| haystack[start..start + needle.len()] == *needle)
}

/// Rank of one query term against an item (lower is better) and the label positions it matched.
fn match_term(label: &[char], detail: &[char], term: &[char]) -> Option<(u32, Vec<usize>)> {
    if let Some(start) = find_substring(label, term) {
        let rank = if start == 0 { 0 } else { 1 + start as u32 };
        return Some((rank, (start..start + term.len()).collect()));
    }
    if let Some(positions) = find_subsequence(label, term) {
        let first = positions.first().copied().unwrap_or(0);
        let last = positions.last().copied().unwrap_or(0);
        return Some((1000 + (last - first) as u32 + first as u32, positions));
    }
    find_substring(detail, term).map(|start| (2000 + start as u32, Vec::new()))
}

/// The leftmost positions at which `term` occurs as a subsequence of `label`.
fn find_subsequence(label: &[char], term: &[char]) -> Option<Vec<usize>> {
    let mut positions = Vec::with_capacity(term.len());
    let mut next = 0usize;
    for &wanted in term {
        let found = (next..label.len()).find(|&i| label[i] == wanted)?;
        positions.push(found);
        next = found + 1;
    }
    Some(positions)
}

fn match_item(item: &ListItem, terms: &[Vec<char>]) -> Option<(u32, Vec<usize>)> {
    let label: Vec<char> = item.label.chars().map(lower).collect();
    let detail: Vec<char> = item.detail.chars().map(lower).collect();
    let mut rank = 0u32;
    let mut positions: Vec<usize> = Vec::new();
    for term in terms {
        let (term_rank, term_positions) = match_term(&label, &detail, term)?;
        rank += term_rank;
        positions.extend(term_positions);
    }
    positions.sort_unstable();
    positions.dedup();
    Some((rank, positions))
}

impl ListState {
    /// A list of `items`, wrap-around on, no typing filter, first enabled item selected.
    pub fn new(items: Vec<ListItem>) -> ListState {
        let mut state = ListState {
            items,
            filter: String::new(),
            rows: Rc::new(Vec::new()),
            selected: 0,
            wrap_around: true,
            filterable: false,
            empty_text: "No matches".to_string(),
            styles: ListStyles::default(),
            view: Rc::new(View::default()),
        };
        state.refilter(None);
        state
    }

    /// Switches wrap-around at the ends of the list.
    pub fn with_wrap_around(mut self, on: bool) -> ListState {
        self.wrap_around = on;
        self
    }

    /// Lets typed characters edit the filter in [`ListState::handle`].
    pub fn with_typing_filter(mut self, on: bool) -> ListState {
        self.filterable = on;
        self
    }

    /// Sets the text shown when nothing matches.
    pub fn with_empty_text(mut self, text: impl Into<String>) -> ListState {
        self.empty_text = text.into();
        self
    }

    /// Sets the drawing styles.
    pub fn with_styles(mut self, styles: ListStyles) -> ListState {
        self.styles = styles;
        self
    }

    /// All items, filtered or not.
    pub fn items(&self) -> &[ListItem] {
        &self.items
    }

    /// Number of items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True without items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Number of items that match the filter.
    pub fn visible_len(&self) -> usize {
        self.rows.len()
    }

    /// The items that match the filter, best match first, with their index in [`ListState::items`].
    pub fn visible_items(&self) -> impl Iterator<Item = (usize, &ListItem)> {
        self.rows
            .iter()
            .map(|row| (row.item, &self.items[row.item]))
    }

    /// The current filter query.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Replaces the items. The selection stays on the item with the same label when there is
    /// one.
    pub fn set_items(&mut self, items: Vec<ListItem>) {
        let keep = self.selected_item().map(|item| item.label.clone());
        self.items = items;
        self.refilter(keep);
    }

    /// Sets the filter query and re-ranks. The selection stays on its item when that still
    /// matches, else moves to the first enabled match.
    pub fn set_filter(&mut self, query: &str) {
        let keep = self.selected_item().map(|item| item.label.clone());
        self.filter = query.to_string();
        self.refilter(keep);
    }

    fn refilter(&mut self, keep: Option<String>) {
        let terms: Vec<Vec<char>> = self
            .filter
            .split_whitespace()
            .map(|term| term.chars().map(lower).collect())
            .collect();
        let mut ranked: Vec<(u32, usize, Vec<usize>)> = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            if let Some((rank, positions)) = match_item(item, &terms) {
                ranked.push((rank, index, positions));
            }
        }
        ranked.sort_by_key(|(rank, index, _)| (*rank, *index));
        let rows: Vec<RowData> = ranked
            .into_iter()
            .map(|(_, index, matched)| {
                let item = &self.items[index];
                RowData {
                    item: index,
                    label: item.label.clone(),
                    detail: item.detail.clone(),
                    enabled: item.enabled,
                    matched,
                }
            })
            .collect();
        self.rows = Rc::new(rows);
        self.selected = keep
            .and_then(|label| {
                self.rows
                    .iter()
                    .position(|row| row.label == label && row.enabled)
            })
            .or_else(|| self.rows.iter().position(|row| row.enabled))
            .unwrap_or(0);
        self.view.top.set(0);
    }

    /// Position of the selection among the visible items.
    pub fn selected_position(&self) -> Option<usize> {
        self.rows
            .get(self.selected)
            .filter(|row| row.enabled)
            .map(|_| self.selected)
    }

    /// Index of the selected item in [`ListState::items`].
    pub fn selected_index(&self) -> Option<usize> {
        self.selected_position()
            .map(|position| self.rows[position].item)
    }

    /// The selected item.
    pub fn selected_item(&self) -> Option<&ListItem> {
        self.selected_index().map(|index| &self.items[index])
    }

    /// Selects the visible item at `position` when it is enabled. Returns whether it was.
    pub fn select_position(&mut self, position: usize) -> bool {
        match self.rows.get(position) {
            Some(row) if row.enabled => {
                self.selected = position;
                true
            }
            _ => false,
        }
    }

    /// Selects the item with this index in [`ListState::items`] when it is visible and enabled.
    pub fn select_item(&mut self, index: usize) -> bool {
        match self.rows.iter().position(|row| row.item == index) {
            Some(position) => self.select_position(position),
            None => false,
        }
    }

    fn step(&mut self, forward: bool) -> bool {
        let count = self.rows.len();
        if count == 0 {
            return false;
        }
        let mut position = self.selected.min(count - 1);
        for _ in 0..count {
            let next = if forward {
                if position + 1 < count {
                    position + 1
                } else if self.wrap_around {
                    0
                } else {
                    return false;
                }
            } else if position > 0 {
                position - 1
            } else if self.wrap_around {
                count - 1
            } else {
                return false;
            };
            position = next;
            if self.rows[position].enabled {
                let moved = position != self.selected;
                self.selected = position;
                return moved;
            }
        }
        false
    }

    /// Moves the selection down to the next enabled item (wrapping to the top when enabled).
    pub fn select_next(&mut self) -> bool {
        self.step(true)
    }

    /// Moves the selection up to the previous enabled item (wrapping to the bottom when enabled).
    pub fn select_prev(&mut self) -> bool {
        self.step(false)
    }

    /// Selects the first enabled item.
    pub fn select_first(&mut self) -> bool {
        match self.rows.iter().position(|row| row.enabled) {
            Some(position) => {
                let moved = position != self.selected;
                self.selected = position;
                moved
            }
            None => false,
        }
    }

    /// Selects the last enabled item.
    pub fn select_last(&mut self) -> bool {
        match self.rows.iter().rposition(|row| row.enabled) {
            Some(position) => {
                let moved = position != self.selected;
                self.selected = position;
                moved
            }
            None => false,
        }
    }

    fn page_rows(&self) -> usize {
        self.view.height.get().saturating_sub(1).max(1)
    }

    /// Moves up by one window (never wrapping), landing on an enabled item.
    pub fn page_up(&mut self) -> bool {
        let target = self.selected.saturating_sub(self.page_rows());
        self.land(target, false)
    }

    /// Moves down by one window (never wrapping), landing on an enabled item.
    pub fn page_down(&mut self) -> bool {
        let target = (self.selected + self.page_rows()).min(self.rows.len().saturating_sub(1));
        self.land(target, true)
    }

    /// Selects the enabled item nearest to `target`, searching in the direction of travel first.
    fn land(&mut self, target: usize, forward: bool) -> bool {
        let count = self.rows.len();
        if count == 0 {
            return false;
        }
        let order: Vec<usize> = if forward {
            (target..count).chain((0..target).rev()).collect()
        } else {
            (0..=target).rev().chain(target + 1..count).collect()
        };
        match order.into_iter().find(|&i| self.rows[i].enabled) {
            Some(position) => {
                let moved = position != self.selected;
                self.selected = position;
                moved
            }
            None => false,
        }
    }

    /// Selects the row shown `row` rows below the top of the window (a mouse click). Returns the
    /// item index when that row exists and is enabled.
    pub fn click(&mut self, row: usize) -> Option<usize> {
        let position = self.view.top.get() + row;
        if self.select_position(position) {
            self.selected_index()
        } else {
            None
        }
    }

    /// Handles a key: Up/Down/Ctrl+P/Ctrl+N, PageUp/PageDown, Home/End, Enter (accept), Escape
    /// and, with [`ListState::with_typing_filter`], typed characters, Backspace and Ctrl+U.
    pub fn handle(&mut self, key: &KeyEvent) -> ListOutcome {
        let ctrl = key.mods.contains(Mods::CTRL);
        let alt = key.mods.contains(Mods::ALT);
        match key.code {
            KeyCode::Up => {
                self.select_prev();
                ListOutcome::Moved
            }
            KeyCode::Down => {
                self.select_next();
                ListOutcome::Moved
            }
            KeyCode::PageUp => {
                self.page_up();
                ListOutcome::Moved
            }
            KeyCode::PageDown => {
                self.page_down();
                ListOutcome::Moved
            }
            KeyCode::Home => {
                self.select_first();
                ListOutcome::Moved
            }
            KeyCode::End => {
                self.select_last();
                ListOutcome::Moved
            }
            KeyCode::Enter => match self.selected_index() {
                Some(index) => ListOutcome::Accept(index),
                None => ListOutcome::Ignored,
            },
            KeyCode::Esc => {
                if self.filterable && !self.filter.is_empty() {
                    self.set_filter("");
                    ListOutcome::Filtered
                } else {
                    ListOutcome::Cancel
                }
            }
            KeyCode::Char('p') if ctrl && !alt => {
                self.select_prev();
                ListOutcome::Moved
            }
            KeyCode::Char('n') if ctrl && !alt => {
                self.select_next();
                ListOutcome::Moved
            }
            KeyCode::Char('u') if ctrl && !alt && self.filterable => {
                if self.filter.is_empty() {
                    ListOutcome::Ignored
                } else {
                    self.set_filter("");
                    ListOutcome::Filtered
                }
            }
            KeyCode::Backspace if self.filterable => {
                if self.filter.pop().is_some() {
                    let query = self.filter.clone();
                    self.set_filter(&query);
                    ListOutcome::Filtered
                } else {
                    ListOutcome::Ignored
                }
            }
            _ => match key.text() {
                Some(c) if self.filterable && !c.is_control() => {
                    let mut query = self.filter.clone();
                    query.push(c);
                    self.set_filter(&query);
                    ListOutcome::Filtered
                }
                _ => ListOutcome::Ignored,
            },
        }
    }

    fn render_data(&self) -> RenderData {
        RenderData {
            rows: self.rows.clone(),
            selected: self.selected,
            empty_text: self.empty_text.clone(),
            styles: self.styles,
        }
    }

    /// The rows of a window of `height` rows and `width` columns that keeps the selection
    /// visible, as styled lines (the window starts where the last drawn window did).
    pub fn lines_for_render(&self, width: usize, height: usize) -> Vec<Line> {
        let data = self.render_data();
        let top = data.window_top(self.view.top.get(), height);
        data.lines(width, height, top)
    }

    /// A node showing the list, at most `max_rows` rows tall (at least one row, which shows the
    /// empty text when nothing matches). It fills the width it is given.
    pub fn node(&self, max_rows: u16) -> Node {
        let rows = (self.rows.len().min(usize::from(max_rows)) as u16).max(1);
        self.node_sized(Size::Fixed(rows))
    }

    /// [`ListState::node`] with any height (for example `Size::Flex(1)`).
    pub fn node_sized(&self, height: Size) -> Node {
        let data = self.render_data();
        let view = self.view.clone();
        Node::custom(move |canvas| {
            let (width, rows) = (canvas.width(), canvas.height());
            let top = data.window_top(view.top.get(), rows);
            view.top.set(top);
            view.height.set(rows);
            for (y, line) in data.lines(width, rows, top).iter().enumerate() {
                let mut x = 0i32;
                for span in &line.spans {
                    canvas.put(x, y as i32, &span.text, span.style);
                    x += span.width() as i32;
                }
            }
        })
        .width(Size::Flex(1))
        .height(height)
    }
}

impl RenderData {
    fn window_top(&self, top: usize, height: usize) -> usize {
        if height == 0 {
            return 0;
        }
        let mut top = top.min(self.rows.len().saturating_sub(1));
        if self.selected < top {
            top = self.selected;
        } else if self.selected >= top + height {
            top = self.selected + 1 - height;
        }
        top.min(self.rows.len().saturating_sub(height))
    }

    fn lines(&self, width: usize, height: usize, top: usize) -> Vec<Line> {
        if self.rows.is_empty() {
            if height == 0 || width == 0 {
                return Vec::new();
            }
            let text = truncate_with_ellipsis(&self.empty_text, width);
            return vec![Line::plain(text, self.styles.empty)];
        }
        self.rows
            .iter()
            .enumerate()
            .skip(top)
            .take(height)
            .map(|(position, row)| self.row_line(row, position == self.selected, width))
            .collect()
    }

    fn row_line(&self, row: &RowData, selected: bool, width: usize) -> Line {
        let styles = &self.styles;
        let base = if selected {
            styles.selected
        } else if row.enabled {
            styles.normal
        } else {
            styles.disabled
        };
        let marker = if selected { "\u{25b8} " } else { "  " };
        let detail_style = if selected {
            base.patch(styles.detail)
        } else {
            styles.detail
        };
        let mut detail = row.detail.clone();
        let mut detail_cols = str_width(&detail);
        let room = width.saturating_sub(2);
        let label_cols = str_width(&row.label);
        let gap = usize::from(detail_cols > 0);
        // When both do not fit, the detail keeps at most half of the room and the label the rest.
        if label_cols + gap + detail_cols > room && detail_cols > room / 2 {
            detail = truncate_with_ellipsis(&detail, room / 2);
            detail_cols = str_width(&detail);
        }
        let gap = usize::from(detail_cols > 0);
        let label_room = room.saturating_sub(detail_cols + gap);
        let label = truncate_with_ellipsis(&row.label, label_room);
        let mut spans: Vec<Span> = vec![Span::new(marker, base)];
        let kept = label.chars().count();
        let mut run = String::new();
        let mut run_matched = false;
        for (index, c) in label.chars().enumerate() {
            let is_match = row.matched.contains(&index) && index < kept;
            if !run.is_empty() && is_match != run_matched {
                let style = if run_matched {
                    base.patch(styles.matched)
                } else {
                    base
                };
                spans.push(Span::new(std::mem::take(&mut run), style));
            }
            run_matched = is_match;
            run.push(c);
        }
        if !run.is_empty() {
            let style = if run_matched {
                base.patch(styles.matched)
            } else {
                base
            };
            spans.push(Span::new(run, style));
        }
        let used = 2 + str_width(&label);
        let pad = width.saturating_sub(used + detail_cols);
        if detail_cols > 0 {
            spans.push(Span::new(" ".repeat(pad), base));
            spans.push(Span::new(detail, detail_style));
        } else if selected {
            spans.push(Span::new(" ".repeat(pad), base));
        }
        Line::new(spans)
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

    fn items(labels: &[&str]) -> Vec<ListItem> {
        labels.iter().map(|l| ListItem::new(*l)).collect()
    }

    fn list(labels: &[&str]) -> ListState {
        ListState::new(items(labels))
    }

    fn labels(state: &ListState) -> Vec<&str> {
        state
            .visible_items()
            .map(|(_, item)| item.label.as_str())
            .collect()
    }

    fn selected(state: &ListState) -> Option<&str> {
        state.selected_item().map(|item| item.label.as_str())
    }

    fn press(state: &mut ListState, code: KeyCode) -> ListOutcome {
        state.handle(&KeyEvent::plain(code))
    }

    #[test]
    fn selection_starts_on_the_first_item_and_wraps_around() {
        let mut state = list(&["a", "b", "c"]);
        assert_eq!(selected(&state), Some("a"));
        assert!(state.select_next());
        assert!(state.select_next());
        assert_eq!(selected(&state), Some("c"));
        assert!(state.select_next(), "wraps to the first");
        assert_eq!(selected(&state), Some("a"));
        assert!(state.select_prev(), "wraps to the last");
        assert_eq!(selected(&state), Some("c"));
    }

    #[test]
    fn without_wrap_around_the_ends_stop() {
        let mut state = list(&["a", "b"]).with_wrap_around(false);
        assert!(!state.select_prev());
        assert!(state.select_next());
        assert!(!state.select_next());
        assert_eq!(selected(&state), Some("b"));
    }

    #[test]
    fn disabled_items_are_skipped() {
        let mut state = ListState::new(vec![
            ListItem::new("off").disabled(),
            ListItem::new("one"),
            ListItem::new("gap").disabled(),
            ListItem::new("two"),
        ]);
        assert_eq!(
            selected(&state),
            Some("one"),
            "starts on the first enabled item"
        );
        state.select_next();
        assert_eq!(selected(&state), Some("two"));
        state.select_next();
        assert_eq!(
            selected(&state),
            Some("one"),
            "wraps over the disabled first item"
        );
        state.select_prev();
        assert_eq!(selected(&state), Some("two"));
        assert!(!state.select_position(2));
        assert!(state.select_item(1));
        assert_eq!(state.selected_index(), Some(1));
        let all_off = ListState::new(vec![ListItem::new("x").disabled()]);
        assert_eq!(all_off.selected_item(), None);
        let mut all_off = all_off;
        assert!(!all_off.select_next());
    }

    #[test]
    fn filter_ranks_prefix_then_substring_then_subsequence() {
        let mut state = list(&["config set", "reset", "settings", "snapshot", "seat"]);
        state.set_filter("set");
        assert_eq!(
            labels(&state),
            vec!["settings", "reset", "config set", "seat"]
        );
        state.set_filter("sat");
        assert_eq!(labels(&state), vec!["seat", "snapshot"]);
        state.set_filter("snp");
        assert_eq!(labels(&state), vec!["snapshot"]);
        state.set_filter("zzz");
        assert!(labels(&state).is_empty());
        assert_eq!(state.selected_item(), None);
        state.set_filter("");
        assert_eq!(state.visible_len(), 5);
    }

    #[test]
    fn filter_is_case_insensitive_and_needs_every_term() {
        let mut state = ListState::new(vec![
            ListItem::new("Switch Model").detail("gpt big"),
            ListItem::new("Switch Mode").detail("plan"),
            ListItem::new("Model Info"),
        ]);
        state.set_filter("MODEL switch");
        assert_eq!(labels(&state), vec!["Switch Model"]);
        state.set_filter("plan");
        assert_eq!(
            labels(&state),
            vec!["Switch Mode"],
            "the detail is searched last"
        );
        state.set_filter("  ");
        assert_eq!(state.visible_len(), 3);
    }

    #[test]
    fn selection_survives_a_filter_that_keeps_it() {
        let mut state = list(&["alpha", "beta", "gamma", "delta"]);
        state.select_item(2);
        state.set_filter("a");
        assert_eq!(selected(&state), Some("gamma"));
        state.set_filter("bet");
        assert_eq!(selected(&state), Some("beta"));
        state.set_filter("");
        assert_eq!(selected(&state), Some("beta"));
    }

    #[test]
    fn set_items_keeps_the_selection_by_label() {
        let mut state = list(&["a", "b", "c"]);
        state.select_item(1);
        state.set_items(items(&["x", "c", "b"]));
        assert_eq!(selected(&state), Some("b"));
        state.set_items(items(&["q"]));
        assert_eq!(selected(&state), Some("q"));
        state.set_items(Vec::new());
        assert!(state.is_empty());
        assert_eq!(state.selected_item(), None);
    }

    #[test]
    fn keys_drive_selection_accept_and_cancel() {
        let mut state = list(&["a", "b", "c"]);
        assert_eq!(press(&mut state, KeyCode::Down), ListOutcome::Moved);
        assert_eq!(press(&mut state, KeyCode::Enter), ListOutcome::Accept(1));
        assert_eq!(state.handle(&KeyEvent::ctrl('n')), ListOutcome::Moved);
        assert_eq!(selected(&state), Some("c"));
        assert_eq!(state.handle(&KeyEvent::ctrl('p')), ListOutcome::Moved);
        assert_eq!(press(&mut state, KeyCode::End), ListOutcome::Moved);
        assert_eq!(selected(&state), Some("c"));
        assert_eq!(press(&mut state, KeyCode::Home), ListOutcome::Moved);
        assert_eq!(selected(&state), Some("a"));
        assert_eq!(press(&mut state, KeyCode::Esc), ListOutcome::Cancel);
        assert_eq!(press(&mut state, KeyCode::Tab), ListOutcome::Ignored);
        assert_eq!(
            state.handle(&KeyEvent::plain(KeyCode::Char('x'))),
            ListOutcome::Ignored
        );
        assert_eq!(
            press(&mut ListState::new(Vec::new()), KeyCode::Enter),
            ListOutcome::Ignored
        );
    }

    #[test]
    fn typing_filter_edits_the_query() {
        let mut state = list(&["apple", "apricot", "banana"]).with_typing_filter(true);
        let typed =
            |state: &mut ListState, c: char| state.handle(&KeyEvent::plain(KeyCode::Char(c)));
        assert_eq!(typed(&mut state, 'a'), ListOutcome::Filtered);
        assert_eq!(typed(&mut state, 'p'), ListOutcome::Filtered);
        assert_eq!(labels(&state), vec!["apple", "apricot"]);
        assert_eq!(typed(&mut state, 'r'), ListOutcome::Filtered);
        assert_eq!(labels(&state), vec!["apricot"]);
        assert_eq!(press(&mut state, KeyCode::Backspace), ListOutcome::Filtered);
        assert_eq!(state.filter(), "ap");
        assert_eq!(
            press(&mut state, KeyCode::Esc),
            ListOutcome::Filtered,
            "escape clears first"
        );
        assert_eq!(state.filter(), "");
        assert_eq!(press(&mut state, KeyCode::Esc), ListOutcome::Cancel);
        assert_eq!(press(&mut state, KeyCode::Backspace), ListOutcome::Ignored);
        typed(&mut state, 'b');
        assert_eq!(state.handle(&KeyEvent::ctrl('u')), ListOutcome::Filtered);
        assert_eq!(state.visible_len(), 3);
    }

    #[test]
    fn paging_uses_the_drawn_height() {
        let labels: Vec<String> = (0..30).map(|i| format!("item {i}")).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let mut state = list(&refs);
        let mut grid = Grid::new(20, 6);
        let root = Node::row(vec![state.node_sized(Size::Fixed(6))]);
        paint(&layout(&root, Rect::from_size(20, 6)), &mut grid);
        assert!(state.page_down());
        assert_eq!(state.selected_position(), Some(5));
        assert!(state.page_down());
        assert_eq!(state.selected_position(), Some(10));
        assert!(state.page_up());
        assert_eq!(state.selected_position(), Some(5));
        state.select_last();
        assert!(!state.page_down());
        assert!(state.page_up());
        assert_eq!(state.selected_position(), Some(24));
    }

    fn render(state: &ListState, cols: u16, rows: u16) -> Grid {
        let mut grid = Grid::new(cols, rows);
        let root = Node::row(vec![state.node_sized(Size::Fixed(rows))]);
        paint(&layout(&root, Rect::from_size(cols, rows)), &mut grid);
        grid
    }

    #[test]
    fn rows_show_marker_label_and_right_aligned_detail() {
        let state = ListState::new(vec![
            ListItem::new("/model").detail("switch model"),
            ListItem::new("/mode"),
            ListItem::new("/effort").disabled(),
        ]);
        let grid = render(&state, 24, 3);
        assert_eq!(
            grid.text_lines(),
            vec!["\u{25b8} /model    switch model", "  /mode", "  /effort"]
        );
        assert_eq!(
            grid.cell(0, 0).map(|c| c.style),
            Some(Style::new().reverse())
        );
        assert_eq!(
            grid.cell(23, 0)
                .map(|c| c.style.attrs.contains(Attrs::REVERSE)),
            Some(true)
        );
        assert!(
            grid.cell(5, 1)
                .is_some_and(|c| !c.style.attrs.contains(Attrs::REVERSE))
        );
        assert!(
            grid.cell(3, 2)
                .is_some_and(|c| c.style.attrs.contains(Attrs::DIM))
        );
    }

    #[test]
    fn matched_characters_are_highlighted() {
        let mut state = list(&["settings", "reset"]).with_styles(ListStyles {
            matched: Style::new().fg(Color::Indexed(3)),
            selected: Style::new(),
            ..ListStyles::default()
        });
        state.set_filter("set");
        let grid = render(&state, 12, 2);
        assert_eq!(grid.text_lines()[0], "\u{25b8} settings");
        assert_eq!(grid.cell(2, 0).map(|c| c.style.fg), Some(Color::Indexed(3)));
        assert_eq!(grid.cell(4, 0).map(|c| c.style.fg), Some(Color::Indexed(3)));
        assert_eq!(grid.cell(5, 0).map(|c| c.style.fg), Some(Color::Default));
        assert_eq!(grid.cell(5, 1).map(|c| c.style.fg), Some(Color::Indexed(3)));
    }

    #[test]
    fn long_labels_are_truncated_and_details_keep_their_room() {
        let state = ListState::new(vec![
            ListItem::new("a very long label indeed").detail("tag"),
        ]);
        let lines = state.lines_for_render(14, 1);
        assert_eq!(lines[0].text(), "\u{25b8} a very \u{2026} tag");
        assert_eq!(lines[0].width(), 14);
        for width in 0..30 {
            for line in state.lines_for_render(width, 3) {
                assert!(line.width() <= width.max(2), "{width}: {:?}", line.text());
            }
        }
    }

    #[test]
    fn the_window_follows_the_selection() {
        let labels: Vec<String> = (0..10).map(|i| format!("row{i}")).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let mut state = list(&refs);
        assert_eq!(
            render(&state, 8, 3).text_lines(),
            vec!["\u{25b8} row0", "  row1", "  row2"]
        );
        state.select_item(4);
        assert_eq!(
            render(&state, 8, 3).text_lines(),
            vec!["  row2", "  row3", "\u{25b8} row4"]
        );
        state.select_item(9);
        assert_eq!(
            render(&state, 8, 3).text_lines(),
            vec!["  row7", "  row8", "\u{25b8} row9"]
        );
        state.select_item(0);
        assert_eq!(render(&state, 8, 3).text_lines()[0], "\u{25b8} row0");
        assert_eq!(state.click(2), Some(2));
        assert_eq!(state.selected_index(), Some(2));
        assert_eq!(state.click(12), None);
    }

    #[test]
    fn nothing_matching_shows_the_empty_text() {
        let mut state = list(&["a"]).with_empty_text("nothing here");
        state.set_filter("zz");
        assert_eq!(render(&state, 20, 2).text_lines(), vec!["nothing here", ""]);
        assert_eq!(state.node(8).height, Size::Fixed(1));
        let state = list(&["a", "b", "c"]);
        assert_eq!(state.node(2).height, Size::Fixed(2));
        assert_eq!(state.node(9).height, Size::Fixed(3));
    }

    #[test]
    fn clone_does_not_share_the_view() {
        let state = list(&["a", "b"]);
        let copy = state.clone();
        render(&state, 8, 2);
        assert_eq!(copy.view.height.get(), 0);
        assert_eq!(state.view.height.get(), 2);
        assert_eq!(labels(&copy), vec!["a", "b"]);
    }
}
