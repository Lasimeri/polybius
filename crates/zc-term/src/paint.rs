//! Painting a laid-out tree into the cell grid.
//!
//! [`paint`] walks a [`LayoutTree`] in pre-order and writes cells: the node's fill, then its own
//! content (text rows, frame and title, scrollbar, a custom painter), then its children, so later
//! siblings and deeper nodes cover earlier ones. Everything is clipped to the node's visible area
//! (the intersection of its ancestors' content areas), which is how a scrolled viewport hides the
//! rows above and below it.
//!
//! Style inheritance: a node's `fill` is laid under everything painted inside it. Text and frame
//! styles are patched over the accumulated fill (`Style::patch`: a colour of `Default` lets the
//! fill show through, attributes add), so a text span without a background keeps the panel colour
//! it sits on. Custom painters get the same behaviour through [`Canvas`].
//!
//! The text cursor is set with [`Canvas::set_cursor`] (it ends up in `Grid::cursor`).

use crate::cell::Style;
use crate::grid::Grid;
use crate::layout::{Body, LNode, LayoutTree, ScrollBar};
use crate::node::{Border, Rect, TextAlign};
use crate::widgets::scroll;
use crate::wrap::{Line, Span, truncate_spans};

/// Frame glyphs: top-left, top, top-right, left, right, bottom-left, bottom, bottom-right.
const fn glyphs(border: Border) -> Option<[&'static str; 8]> {
    match border {
        Border::None => None,
        Border::Single => Some(["┌", "─", "┐", "│", "│", "└", "─", "┘"]),
        Border::Rounded => Some(["╭", "─", "╮", "│", "│", "╰", "─", "╯"]),
        Border::Heavy => Some(["┏", "━", "┓", "┃", "┃", "┗", "━", "┛"]),
    }
}

/// The scrollbar track glyph.
const TRACK: &str = "│";
/// The scrollbar thumb glyph.
const THUMB: &str = "┃";

/// A clipped drawing surface for one node. Coordinates are relative to the node's top-left cell;
/// anything outside the node's visible area is silently dropped.
pub struct Canvas<'a> {
    grid: &'a mut Grid,
    rect: Rect,
    visible: Rect,
    base: Style,
}

fn to_u16(value: i32) -> u16 {
    value.clamp(0, i32::from(u16::MAX)) as u16
}

impl<'a> Canvas<'a> {
    /// A canvas over `rect` (screen coordinates) that draws only inside `clip`, layering styles
    /// over `base`.
    pub fn new(grid: &'a mut Grid, rect: Rect, clip: Rect, base: Style) -> Canvas<'a> {
        Canvas {
            grid,
            rect,
            visible: rect.intersect(&clip),
            base,
        }
    }

    /// Width of the node in columns.
    pub fn width(&self) -> usize {
        self.rect.w.max(0) as usize
    }

    /// Height of the node in rows.
    pub fn height(&self) -> usize {
        self.rect.h.max(0) as usize
    }

    /// The node's rectangle in screen coordinates.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// The part of the node that is on screen and not clipped, in screen coordinates.
    pub fn visible(&self) -> Rect {
        self.visible
    }

    /// The style the node's ancestors' fills provide under everything drawn here.
    pub fn base(&self) -> Style {
        self.base
    }

    /// Writes `text` at `(x, y)`, one row, in `style` over the inherited base. Returns the
    /// columns written (clusters cut by the clip edges are dropped and not counted). Control
    /// characters take no cells: pass one row of already wrapped text.
    pub fn put(&mut self, x: i32, y: i32, text: &str, style: Style) -> usize {
        let abs_y = self.rect.y + y;
        if abs_y < self.visible.y || abs_y >= self.visible.bottom() || self.visible.w == 0 {
            return 0;
        }
        self.grid.put_in(
            self.rect.x + x,
            abs_y,
            text,
            self.base.patch(style),
            to_u16(self.visible.x),
            to_u16(self.visible.right()),
        )
    }

    /// Fills the rectangle `(x, y, w, h)` with blanks in `style` over the inherited base.
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, style: Style) {
        let area = Rect {
            x: self.rect.x + x,
            y: self.rect.y + y,
            w: w.max(0),
            h: h.max(0),
        }
        .intersect(&self.visible);
        if area.is_empty() {
            return;
        }
        self.grid.fill(
            to_u16(area.x),
            to_u16(area.y),
            to_u16(area.w),
            to_u16(area.h),
            self.base.patch(style),
        );
    }

    /// Lays `style` over the cells of the rectangle `(x, y, w, h)` that are already painted (the
    /// text stays; colours that are not `Default` replace, attributes add).
    pub fn patch_style(&mut self, x: i32, y: i32, w: i32, h: i32, style: Style) {
        let area = Rect {
            x: self.rect.x + x,
            y: self.rect.y + y,
            w: w.max(0),
            h: h.max(0),
        }
        .intersect(&self.visible);
        if area.is_empty() {
            return;
        }
        self.grid.patch_style(
            to_u16(area.x),
            to_u16(area.y),
            to_u16(area.w),
            to_u16(area.h),
            style,
        );
    }

    /// Shows the terminal's text cursor at `(x, y)` after the frame. Ignored when the cell is not
    /// visible.
    pub fn set_cursor(&mut self, x: i32, y: i32) {
        let (abs_x, abs_y) = (self.rect.x + x, self.rect.y + y);
        if self.visible.contains(abs_x, abs_y) {
            self.grid.set_cursor(Some((to_u16(abs_x), to_u16(abs_y))));
        }
    }
}

/// Paints the tree into `grid`. The grid is not cleared first: call `Grid::clear` (or fill the
/// background with a root node's `fill`) at the start of a frame.
pub fn paint(tree: &LayoutTree, grid: &mut Grid) {
    if !tree.is_empty() {
        paint_node(tree, 0, Style::new(), grid);
    }
}

fn paint_node(tree: &LayoutTree, index: usize, inherited: Style, grid: &mut Grid) {
    let node = &tree.nodes()[index];
    if node.rect.intersect(&node.clip).is_empty() {
        return;
    }
    let mut base = inherited;
    if let Some(fill) = node.fill {
        base = base.patch(fill);
        let mut canvas = Canvas::new(grid, node.rect, node.clip, inherited);
        canvas.fill(0, 0, node.rect.w, node.rect.h, fill);
    }
    paint_body(node, base, grid);
    for &child in &node.children {
        paint_node(tree, child, base, grid);
    }
}

fn paint_body(node: &LNode, base: Style, grid: &mut Grid) {
    match &node.body {
        Body::Plain => {}
        Body::Text { rows, align } => {
            let mut canvas = Canvas::new(grid, node.content, node.clip, base);
            paint_rows(&mut canvas, rows, *align);
        }
        Body::Frame {
            border,
            style,
            title,
        } => {
            let mut canvas = Canvas::new(grid, node.rect, node.clip, base);
            paint_frame(&mut canvas, *border, *style, title);
        }
        Body::Scroll {
            metrics,
            bar: Some(bar),
            ..
        } => {
            let mut canvas = Canvas::new(grid, bar.track, node.clip, base);
            paint_scrollbar(
                &mut canvas,
                bar,
                metrics.content_height,
                metrics.viewport_height,
                metrics.offset,
            );
        }
        Body::Scroll { .. } => {}
        Body::Custom(painter) => {
            let mut canvas = Canvas::new(grid, node.content, node.clip, base);
            (painter.0)(&mut canvas);
        }
    }
}

fn paint_rows(canvas: &mut Canvas<'_>, rows: &[Line], align: TextAlign) {
    let width = canvas.width() as i32;
    for (y, row) in rows.iter().enumerate() {
        let y = y as i32;
        if y >= canvas.height() as i32 {
            break;
        }
        let used = row.width() as i32;
        let mut x = match align {
            TextAlign::Left => 0,
            TextAlign::Center => ((width - used) / 2).max(0),
            TextAlign::Right => (width - used).max(0),
        };
        for span in &row.spans {
            canvas.put(x, y, &span.text, span.style);
            x += span.width() as i32;
        }
    }
}

fn paint_frame(canvas: &mut Canvas<'_>, border: Border, style: Style, title: &[Span]) {
    let Some(set) = glyphs(border) else {
        return;
    };
    let (w, h) = (canvas.width() as i32, canvas.height() as i32);
    if w < 2 || h < 2 {
        return;
    }
    let horizontal = |glyph: &str| glyph.repeat((w - 2) as usize);
    canvas.put(0, 0, set[0], style);
    canvas.put(1, 0, &horizontal(set[1]), style);
    canvas.put(w - 1, 0, set[2], style);
    for y in 1..h - 1 {
        canvas.put(0, y, set[3], style);
        canvas.put(w - 1, y, set[4], style);
    }
    canvas.put(0, h - 1, set[5], style);
    canvas.put(1, h - 1, &horizontal(set[6]), style);
    canvas.put(w - 1, h - 1, set[7], style);
    if w > 4 && !title.is_empty() {
        let fitted = truncate_spans(title, (w - 4) as usize);
        let mut x = 2;
        for span in &fitted {
            canvas.put(x, 0, &span.text, style.patch(span.style));
            x += span.width() as i32;
        }
    }
}

fn paint_scrollbar(
    canvas: &mut Canvas<'_>,
    bar: &ScrollBar,
    content: usize,
    viewport: usize,
    offset: usize,
) {
    let track = bar.track.h.max(0) as usize;
    let thumb = scroll::thumb(track, content, viewport, offset);
    for row in 0..track {
        let in_thumb = thumb.as_ref().is_some_and(|range| range.contains(&row));
        let (glyph, style) = if in_thumb {
            (THUMB, bar.thumb_style)
        } else {
            (TRACK, bar.track_style)
        };
        canvas.put(0, row as i32, glyph, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{Attrs, Color};
    use crate::layout::layout;
    use crate::node::{Align, Justify, Node, NodeId, Size};
    use crate::widgets::scroll::ScrollState;
    use crate::wrap::WrapMode;

    fn render(root: &Node, cols: u16, rows: u16) -> Grid {
        let mut grid = Grid::new(cols, rows);
        let tree = layout(root, Rect::from_size(cols, rows));
        paint(&tree, &mut grid);
        grid
    }

    fn dump(root: &Node, cols: u16, rows: u16) -> Vec<String> {
        render(root, cols, rows).text_lines()
    }

    fn text(s: &str) -> Node {
        Node::label(s, Style::new())
    }

    fn red() -> Style {
        Style::new().fg(Color::Indexed(1))
    }

    #[test]
    fn rounded_box_with_a_title_and_text() {
        let root = Node::boxed(Border::Rounded, text("hello"))
            .title(vec![Span::plain(" Input ")])
            .pad_xy(1, 0);
        assert_eq!(
            dump(&root, 16, 3),
            vec!["╭─ Input ──────╮", "│ hello        │", "╰──────────────╯"]
        );
    }

    #[test]
    fn border_styles_use_their_glyph_sets() {
        for (border, rows) in [
            (Border::Single, vec!["┌──┐", "│  │", "└──┘"]),
            (Border::Heavy, vec!["┏━━┓", "┃  ┃", "┗━━┛"]),
            (Border::None, vec!["", "", ""]),
        ] {
            assert_eq!(dump(&Node::boxed(border, Node::spacer()), 4, 3), rows);
        }
    }

    #[test]
    fn long_titles_are_truncated_and_tiny_boxes_survive() {
        let root = Node::boxed(Border::Single, Node::spacer())
            .title(vec![Span::plain(" A very long title ")]);
        assert_eq!(dump(&root, 12, 3)[0], "┌─ A very…─┐");
        for (w, h) in [(0, 0), (1, 1), (2, 2), (3, 1), (1, 3)] {
            let _ = render(&root, w, h);
        }
        assert_eq!(dump(&root, 2, 2), vec!["┌┐", "└┘"]);
    }

    #[test]
    fn nested_layout_paints_in_place() {
        let root = Node::column(vec![
            Node::row(vec![text("left"), Node::spacer(), text("right")]).h(1),
            Node::spacer(),
            text("bottom").h(1),
        ]);
        assert_eq!(
            dump(&root, 20, 4),
            vec!["left           right", "", "", "bottom"]
        );
    }

    #[test]
    fn text_alignment_inside_the_content_width() {
        let center = text("ab").text_align(TextAlign::Center);
        assert_eq!(dump(&center, 8, 1), vec!["   ab"]);
        let right = text("ab").text_align(TextAlign::Right);
        assert_eq!(dump(&right, 8, 1), vec!["      ab"]);
        let wrapped = text("aa bb").text_align(TextAlign::Right);
        assert_eq!(dump(&wrapped, 4, 2), vec!["  aa", "  bb"]);
    }

    #[test]
    fn wide_characters_and_clipping() {
        let root = text("\u{4f60}\u{597d}\u{4e16}").wrap(WrapMode::NoWrap);
        assert_eq!(dump(&root, 5, 1), vec!["\u{4f60}\u{597d}"]);
        assert_eq!(dump(&root, 6, 1), vec!["\u{4f60}\u{597d}\u{4e16}"]);
        let grid = render(&root, 5, 1);
        assert_eq!(grid.cell(0, 0).map(|c| c.width), Some(2));
        assert_eq!(grid.cell(1, 0).map(|c| c.is_continuation()), Some(true));
        assert_eq!(
            grid.cell(4, 0).map(|c| c.is_blank()),
            Some(true),
            "a half cluster is never drawn"
        );
    }

    #[test]
    fn content_is_clipped_to_the_parent_content_area() {
        let wide = Node::spacer().w(20).h(1).fill(red());
        let framed = Node::boxed(Border::Single, Node::row(vec![wide]).align(Align::Start))
            .w(8)
            .h(3);
        let root = Node::row(vec![framed]).align(Align::Start);
        let grid = render(&root, 20, 3);
        assert_eq!(grid.text_lines()[0], "┌──────┐");
        assert_eq!(grid.cell(8, 1).map(|c| c.is_blank()), Some(true));
        assert_eq!(
            grid.cell(7, 1).map(|c| c.text().to_string()),
            Some("│".to_string())
        );
        assert_eq!(grid.cell(6, 1).map(|c| c.style), Some(red()));
        assert_eq!(grid.cell(8, 1).map(|c| c.style), Some(Style::new()));
    }

    #[test]
    fn fill_shows_through_default_backgrounds_and_text_keeps_its_colours() {
        let panel = Style::new().bg(Color::Indexed(4));
        let root = Node::column(vec![Node::row(vec![Node::label("hi", red())]).h(1)]).fill(panel);
        let grid = render(&root, 6, 2);
        let hi = grid.cell(0, 0).map(|c| c.style);
        assert_eq!(
            hi,
            Some(Style::new().fg(Color::Indexed(1)).bg(Color::Indexed(4)))
        );
        assert_eq!(grid.cell(5, 1).map(|c| c.style), Some(panel));
        let own = Node::label("x", Style::new().bg(Color::Indexed(2))).fill(panel);
        let grid = render(&own, 3, 1);
        assert_eq!(grid.cell(0, 0).map(|c| c.style.bg), Some(Color::Indexed(2)));
        assert_eq!(grid.cell(1, 0).map(|c| c.style.bg), Some(Color::Indexed(4)));
    }

    #[test]
    fn nested_fills_stack_and_attributes_add() {
        let outer = Style::new().bg(Color::Indexed(1)).bold();
        let inner = Style::new().bg(Color::Indexed(2));
        let root = Node::column(vec![
            Node::label("a", Style::new().italic()).fill(inner).h(1),
        ])
        .fill(outer);
        let grid = render(&root, 3, 2);
        let style = grid.cell(0, 0).map(|c| c.style).unwrap_or_default();
        assert_eq!(style.bg, Color::Indexed(2));
        assert!(style.attrs.contains(Attrs::BOLD) && style.attrs.contains(Attrs::ITALIC));
        assert_eq!(grid.cell(2, 1).map(|c| c.style), Some(outer));
    }

    #[test]
    fn scroll_shows_the_window_and_a_scrollbar() {
        let mut state = ScrollState::new();
        let lines =
            |n: usize| -> Vec<Node> { (0..n).map(|i| text(&format!("line {i}"))).collect() };
        let build = |state: &ScrollState| {
            Node::scroll(state, Node::column(lines(10)))
                .scrollbar(Style::new(), Style::new().bold())
                .id(NodeId(1))
        };
        let tree = layout(&build(&state), Rect::from_size(10, 4));
        state.apply_metrics(tree.scroll_metrics(NodeId(1)).unwrap_or_default());
        assert_eq!(state.content_height(), 10);
        let mut grid = Grid::new(10, 4);
        paint(&tree, &mut grid);
        assert_eq!(
            grid.text_lines(),
            vec!["line 0   ┃", "line 1   ┃", "line 2   │", "line 3   │"]
        );
        state.scroll_by(6);
        let tree = layout(&build(&state), Rect::from_size(10, 4));
        let mut grid = Grid::new(10, 4);
        paint(&tree, &mut grid);
        assert_eq!(
            grid.text_lines(),
            vec!["line 6   │", "line 7   │", "line 8   ┃", "line 9   ┃"]
        );
        assert_eq!(grid.cell(9, 3).map(|c| c.style), Some(Style::new().bold()));
    }

    #[test]
    fn scrolled_content_never_leaks_outside_the_viewport() {
        let mut state = ScrollState::new();
        state.apply_metrics(crate::widgets::scroll::ScrollMetrics {
            content_height: 10,
            viewport_height: 3,
            offset: 0,
        });
        state.scroll_by(4);
        let lines: Vec<Node> = (0..10).map(|i| text(&format!("row {i}"))).collect();
        let root = Node::column(vec![
            text("head").h(1),
            Node::scroll(&state, Node::column(lines)).h(3),
            text("foot").h(1),
        ]);
        assert_eq!(
            dump(&root, 8, 5),
            vec!["head", "row 4", "row 5", "row 6", "foot"]
        );
    }

    #[test]
    fn custom_painters_draw_clipped_relative_to_their_node() {
        let painter = Node::custom(|canvas| {
            canvas.fill(0, 0, 100, 100, Style::new().bg(Color::Indexed(3)));
            canvas.put(1, 1, "abcdefghijkl", Style::new());
            canvas.put(-3, 0, "xyz12", Style::new());
            canvas.put(0, 99, "never", Style::new());
            canvas.set_cursor(2, 1);
        })
        .w(6)
        .h(3);
        let root = Node::row(vec![text("##"), painter]).align(Align::Start);
        let grid = render(&root, 12, 4);
        assert_eq!(grid.text_lines(), vec!["##12", "   abcde", "", ""]);
        assert_eq!(grid.cursor(), Some((4, 1)));
        assert_eq!(grid.cell(7, 2).map(|c| c.style.bg), Some(Color::Indexed(3)));
        assert_eq!(grid.cell(8, 2).map(|c| c.style.bg), Some(Color::Default));
    }

    #[test]
    fn a_cursor_outside_the_visible_area_is_ignored() {
        let painter = Node::custom(|canvas| canvas.set_cursor(50, 0)).w(4).h(1);
        let grid = render(&painter, 10, 2);
        assert_eq!(grid.cursor(), None);
    }

    #[test]
    fn stack_layers_paint_in_order() {
        let root = Node::stack(vec![
            Node::spacer().fill(Style::new().bg(Color::Indexed(1))),
            Node::boxed(Border::Single, text("hi")).w(6).h(3),
        ])
        .align(Align::Center)
        .justify(Justify::Center);
        let grid = render(&root, 10, 5);
        assert_eq!(grid.text_lines()[1], "  ┌────┐");
        assert_eq!(grid.text_lines()[2], "  │hi  │");
        assert_eq!(grid.cell(0, 0).map(|c| c.style.bg), Some(Color::Indexed(1)));
        assert_eq!(
            grid.cell(5, 2).map(|c| c.style.bg),
            Some(Color::Indexed(1)),
            "a box without a fill leaves the layer below showing in its blank cells"
        );
    }

    #[test]
    fn ellipsis_text_and_percent_columns() {
        let root = Node::row(vec![
            Node::label("abcdefghijklmnop", Style::new())
                .wrap(WrapMode::NoWrap)
                .ellipsis(true)
                .width(Size::Percent(50)),
            text("|"),
        ]);
        assert_eq!(dump(&root, 12, 1), vec!["abcde\u{2026}|"]);
    }

    #[test]
    fn paint_with_an_empty_area_is_harmless() {
        let root = Node::column(vec![text("abc"), Node::boxed(Border::Single, text("x"))]);
        let mut grid = Grid::new(4, 3);
        let tree = layout(&root, Rect::from_size(0, 0));
        paint(&tree, &mut grid);
        assert_eq!(grid.text_lines(), vec!["", "", ""]);
    }
}
