//! Scroll state: the offset of a vertical viewport, follow-tail, page and wheel handling, and the
//! geometry of the scrollbar.
//!
//! The state is a plain struct owned by the application. Each frame the application builds
//! `Node::scroll(&state, content)`; after layout it reads the measured sizes back with
//! `LayoutTree::scroll_metrics(id)` and calls [`ScrollState::apply_metrics`]. That is how the
//! state learns the content height and the viewport height, which page keys, follow-tail and the
//! scrollbar need. (The TypeScript `scrollbox` element reads them from its own layout node.)
//!
//! Follow-tail ("stick to the bottom" for a growing transcript): while it is on, the viewport
//! shows the last rows however the content grows. Scrolling up turns it off; scrolling back to
//! the bottom turns it on again when the state was created with [`ScrollState::following`].

use std::ops::Range;

use crate::event::{KeyCode, KeyEvent, MouseEvent, MouseKind};

/// Sizes the layout measured for one scroll node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollMetrics {
    /// Height of the whole content in rows.
    pub content_height: usize,
    /// Height of the visible viewport in rows.
    pub viewport_height: usize,
    /// The offset the layout applied (after clamping and follow-tail).
    pub offset: usize,
}

/// Where a vertical viewport is, and how it follows its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrollState {
    offset: usize,
    follow_tail: bool,
    auto_follow: bool,
    content_height: usize,
    viewport_height: usize,
    wheel_step: usize,
}

impl Default for ScrollState {
    fn default() -> Self {
        ScrollState::new()
    }
}

impl ScrollState {
    /// A state at the top that does not follow the tail.
    pub fn new() -> ScrollState {
        ScrollState {
            offset: 0,
            follow_tail: false,
            auto_follow: false,
            content_height: 0,
            viewport_height: 0,
            wheel_step: 3,
        }
    }

    /// A state that follows the tail, and follows it again whenever the user scrolls back down to
    /// the bottom.
    pub fn following() -> ScrollState {
        ScrollState {
            follow_tail: true,
            auto_follow: true,
            ..ScrollState::new()
        }
    }

    /// Rows hidden above the viewport.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// True while the viewport sticks to the bottom of the content.
    pub fn follow_tail(&self) -> bool {
        self.follow_tail
    }

    /// Content height as of the last [`ScrollState::apply_metrics`].
    pub fn content_height(&self) -> usize {
        self.content_height
    }

    /// Viewport height as of the last [`ScrollState::apply_metrics`].
    pub fn viewport_height(&self) -> usize {
        self.viewport_height
    }

    /// The largest useful offset (content that does not overflow has 0).
    pub fn max_offset(&self) -> usize {
        self.content_height.saturating_sub(self.viewport_height)
    }

    /// True when the last row of the content is visible.
    pub fn at_bottom(&self) -> bool {
        self.offset >= self.max_offset()
    }

    /// Rows moved by one wheel notch.
    pub fn set_wheel_step(&mut self, rows: usize) {
        self.wheel_step = rows.max(1);
    }

    /// Turns follow-tail on or off. Turning it on jumps to the bottom.
    pub fn set_follow_tail(&mut self, on: bool) {
        self.follow_tail = on;
        if on {
            self.offset = self.max_offset();
        }
    }

    /// Takes the sizes measured by the layout. The offset is clamped to the content, or set to
    /// the bottom while following the tail.
    pub fn apply_metrics(&mut self, metrics: ScrollMetrics) {
        self.content_height = metrics.content_height;
        self.viewport_height = metrics.viewport_height;
        let max = self.max_offset();
        self.offset = if self.follow_tail {
            max
        } else {
            self.offset.min(max)
        };
    }

    /// Moves the viewport by `delta` rows (negative: up). Returns true when the offset changed.
    /// Moving up leaves follow-tail; reaching the bottom re-enters it for a state made by
    /// [`ScrollState::following`].
    pub fn scroll_by(&mut self, delta: isize) -> bool {
        let max = self.max_offset();
        let current = self.offset.min(max);
        let target = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            current.saturating_add(delta.unsigned_abs()).min(max)
        };
        let moved = target != self.offset;
        self.offset = target;
        if delta < 0 && target < max {
            self.follow_tail = false;
        } else if delta > 0 && target >= max && self.auto_follow {
            self.follow_tail = true;
        }
        moved
    }

    /// One row up.
    pub fn line_up(&mut self) -> bool {
        self.scroll_by(-1)
    }

    /// One row down.
    pub fn line_down(&mut self) -> bool {
        self.scroll_by(1)
    }

    fn page_rows(&self) -> isize {
        self.viewport_height.saturating_sub(1).max(1) as isize
    }

    /// One page up (the viewport height minus one row, so one row of context stays).
    pub fn page_up(&mut self) -> bool {
        self.scroll_by(-self.page_rows())
    }

    /// One page down.
    pub fn page_down(&mut self) -> bool {
        self.scroll_by(self.page_rows())
    }

    /// Half a page up.
    pub fn half_page_up(&mut self) -> bool {
        self.scroll_by(-((self.viewport_height / 2).max(1) as isize))
    }

    /// Half a page down.
    pub fn half_page_down(&mut self) -> bool {
        self.scroll_by((self.viewport_height / 2).max(1) as isize)
    }

    /// Jumps to the first row.
    pub fn scroll_to_top(&mut self) -> bool {
        let moved = self.offset != 0;
        self.offset = 0;
        if self.max_offset() > 0 {
            self.follow_tail = false;
        }
        moved
    }

    /// Jumps to the last row and, for a state made by [`ScrollState::following`], follows the
    /// tail again.
    pub fn scroll_to_bottom(&mut self) -> bool {
        let max = self.max_offset();
        let moved = self.offset != max;
        self.offset = max;
        if self.auto_follow {
            self.follow_tail = true;
        }
        moved
    }

    /// Scrolls the least amount that makes the rows `start..start + count` of the content visible
    /// (a block taller than the viewport is aligned to its first row).
    pub fn ensure_visible(&mut self, start: usize, count: usize) -> bool {
        let viewport = self.viewport_height.max(1);
        let before = self.offset;
        if start < self.offset || count >= viewport {
            self.offset = start;
        } else if start + count > self.offset + viewport {
            self.offset = start + count - viewport;
        }
        self.offset = self.offset.min(self.max_offset());
        if self.offset < self.max_offset() {
            self.follow_tail = false;
        }
        self.offset != before
    }

    /// Scrolls for a navigation key (Up, Down, PageUp, PageDown, Home, End). Returns true when the
    /// key belongs to the scroll view, whether or not the offset moved.
    pub fn handle_key(&mut self, key: &KeyEvent) -> bool {
        if !key.mods.is_empty() {
            return false;
        }
        match key.code {
            KeyCode::Up => self.line_up(),
            KeyCode::Down => self.line_down(),
            KeyCode::PageUp => self.page_up(),
            KeyCode::PageDown => self.page_down(),
            KeyCode::Home => self.scroll_to_top(),
            KeyCode::End => self.scroll_to_bottom(),
            _ => return false,
        };
        true
    }

    /// Scrolls for a wheel event. Returns true for a wheel event (the caller decides by position
    /// whether this scroll view receives it, for example with `LayoutTree::scroll_at`).
    pub fn handle_mouse(&mut self, mouse: &MouseEvent) -> bool {
        let step = self.wheel_step as isize;
        match mouse.kind {
            MouseKind::ScrollUp => self.scroll_by(-step),
            MouseKind::ScrollDown => self.scroll_by(step),
            _ => return false,
        };
        true
    }

    /// The thumb of a scrollbar `track_len` rows long, or `None` when the content fits.
    pub fn thumb(&self, track_len: usize) -> Option<Range<usize>> {
        thumb(
            track_len,
            self.content_height,
            self.viewport_height,
            self.offset,
        )
    }
}

/// The thumb of a scrollbar: the rows `start..end` of a track of `track_len` rows that stand for
/// the visible part of `content` rows seen through `viewport` rows at `offset`. The thumb is at
/// least one row long, touches the top at offset 0 and the bottom at the largest offset.
pub fn thumb(
    track_len: usize,
    content: usize,
    viewport: usize,
    offset: usize,
) -> Option<Range<usize>> {
    if track_len == 0 || content <= viewport || viewport == 0 {
        return None;
    }
    let len = (track_len * viewport).div_ceil(content).clamp(1, track_len);
    let max_offset = content - viewport;
    let free = track_len - len;
    let start = (free * offset.min(max_offset) + max_offset / 2) / max_offset;
    Some(start..start + len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Mods, MouseKind};

    fn metrics(state: &mut ScrollState, content: usize, viewport: usize) {
        state.apply_metrics(ScrollMetrics {
            content_height: content,
            viewport_height: viewport,
            offset: 0,
        });
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::plain(code)
    }

    #[test]
    fn offset_is_clamped_to_the_content() {
        let mut state = ScrollState::new();
        metrics(&mut state, 100, 10);
        assert_eq!(state.max_offset(), 90);
        assert!(state.scroll_by(500));
        assert_eq!(state.offset(), 90);
        assert!(!state.scroll_by(1));
        assert!(state.scroll_by(-500));
        assert_eq!(state.offset(), 0);
        assert!(!state.scroll_by(-1));
        metrics(&mut state, 5, 10);
        assert_eq!(state.max_offset(), 0);
        assert_eq!(state.offset(), 0);
    }

    #[test]
    fn shrinking_content_pulls_the_offset_back() {
        let mut state = ScrollState::new();
        metrics(&mut state, 100, 10);
        state.scroll_by(80);
        metrics(&mut state, 50, 10);
        assert_eq!(state.offset(), 40);
        assert!(state.at_bottom());
    }

    #[test]
    fn follow_tail_sticks_to_growing_content() {
        let mut state = ScrollState::following();
        metrics(&mut state, 30, 10);
        assert_eq!(state.offset(), 20);
        metrics(&mut state, 45, 10);
        assert_eq!(state.offset(), 35);
        assert!(state.follow_tail());
    }

    #[test]
    fn scrolling_up_leaves_follow_tail_and_scrolling_down_returns() {
        let mut state = ScrollState::following();
        metrics(&mut state, 100, 10);
        assert!(state.page_up());
        assert!(!state.follow_tail());
        assert_eq!(state.offset(), 90 - 9);
        metrics(&mut state, 120, 10);
        assert_eq!(state.offset(), 81, "frozen while the user reads");
        state.scroll_by(1000);
        assert!(state.follow_tail());
        metrics(&mut state, 130, 10);
        assert_eq!(state.offset(), 120);
    }

    #[test]
    fn a_plain_state_never_turns_follow_tail_on_by_scrolling() {
        let mut state = ScrollState::new();
        metrics(&mut state, 100, 10);
        state.scroll_by(1000);
        assert!(!state.follow_tail());
        state.set_follow_tail(true);
        assert!(state.follow_tail());
        assert_eq!(state.offset(), 90);
    }

    #[test]
    fn pages_keep_one_row_of_context() {
        let mut state = ScrollState::new();
        metrics(&mut state, 100, 10);
        state.page_down();
        assert_eq!(state.offset(), 9);
        state.half_page_down();
        assert_eq!(state.offset(), 14);
        state.half_page_up();
        state.page_up();
        assert_eq!(state.offset(), 0);
        metrics(&mut state, 100, 1);
        state.page_down();
        assert_eq!(state.offset(), 1);
    }

    #[test]
    fn home_and_end_jump() {
        let mut state = ScrollState::following();
        metrics(&mut state, 100, 10);
        assert!(state.handle_key(&key(KeyCode::Home)));
        assert_eq!(state.offset(), 0);
        assert!(!state.follow_tail());
        assert!(state.handle_key(&key(KeyCode::End)));
        assert_eq!(state.offset(), 90);
        assert!(state.follow_tail());
    }

    #[test]
    fn keys_with_modifiers_and_other_keys_are_not_taken() {
        let mut state = ScrollState::new();
        metrics(&mut state, 100, 10);
        assert!(!state.handle_key(&KeyEvent::new(KeyCode::Up, Mods::CTRL)));
        assert!(!state.handle_key(&key(KeyCode::Char('a'))));
        assert!(!state.handle_key(&key(KeyCode::Left)));
        assert!(state.handle_key(&key(KeyCode::Down)));
        assert_eq!(state.offset(), 1);
        assert!(state.handle_key(&key(KeyCode::Up)));
        assert!(
            state.handle_key(&key(KeyCode::Up)),
            "taken even when it cannot move"
        );
    }

    #[test]
    fn wheel_moves_by_the_step() {
        let mut state = ScrollState::new();
        metrics(&mut state, 100, 10);
        let wheel = |kind| MouseEvent {
            kind,
            x: 0,
            y: 0,
            mods: Mods::NONE,
        };
        assert!(state.handle_mouse(&wheel(MouseKind::ScrollDown)));
        assert_eq!(state.offset(), 3);
        state.set_wheel_step(5);
        state.handle_mouse(&wheel(MouseKind::ScrollDown));
        assert_eq!(state.offset(), 8);
        state.handle_mouse(&wheel(MouseKind::ScrollUp));
        assert_eq!(state.offset(), 3);
        assert!(!state.handle_mouse(&wheel(MouseKind::Move)));
    }

    #[test]
    fn ensure_visible_scrolls_the_least() {
        let mut state = ScrollState::new();
        metrics(&mut state, 100, 10);
        assert!(!state.ensure_visible(2, 3));
        assert_eq!(state.offset(), 0);
        assert!(state.ensure_visible(12, 2));
        assert_eq!(state.offset(), 4);
        assert!(state.ensure_visible(1, 1));
        assert_eq!(state.offset(), 1);
        assert!(state.ensure_visible(50, 30));
        assert_eq!(state.offset(), 50);
        assert!(state.ensure_visible(99, 1));
        assert_eq!(state.offset(), 90);
    }

    #[test]
    fn thumb_geometry() {
        assert_eq!(thumb(10, 10, 10, 0), None);
        assert_eq!(thumb(10, 5, 10, 0), None);
        assert_eq!(thumb(0, 100, 10, 0), None);
        assert_eq!(thumb(10, 20, 10, 0), Some(0..5));
        assert_eq!(thumb(10, 20, 10, 10), Some(5..10));
        assert_eq!(thumb(10, 20, 10, 5), Some(3..8));
        let tiny = thumb(10, 10_000, 10, 0).unwrap_or(0..0);
        assert_eq!(tiny, 0..1, "at least one row");
        for offset in 0..=90 {
            let range = thumb(20, 100, 10, offset).unwrap_or(0..0);
            assert!(range.end <= 20 && range.start < range.end);
        }
        assert_eq!(thumb(20, 100, 10, 90).map(|r| r.end), Some(20));
    }

    #[test]
    fn state_thumb_uses_applied_metrics() {
        let mut state = ScrollState::new();
        metrics(&mut state, 20, 10);
        assert_eq!(state.thumb(10), Some(0..5));
        state.scroll_by(10);
        assert_eq!(state.thumb(10), Some(5..10));
    }
}
