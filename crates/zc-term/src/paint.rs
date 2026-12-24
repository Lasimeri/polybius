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

use crate::cell::{Color, Style};
use crate::grid::Grid;
use crate::layout::{Body, LNode, LayoutOptions, LayoutTree, ScrollBar, TableGrid};
use crate::node::{Border, Rect, TextAlign};
use crate::widgets::scroll;
use crate::width::grapheme_cells;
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

    /// Writes a blank that lets through what is under it: a letter there stays as it is; another
    /// blank takes the colour and the attributes of `style` and keeps its background.
    fn put_clear_blank(&mut self, x: i32, y: i32, style: Style) {
        let (abs_x, abs_y) = (self.rect.x + x, self.rect.y + y);
        if !self.visible.contains(abs_x, abs_y) {
            return;
        }
        let under = self.grid.cell(to_u16(abs_x), to_u16(abs_y));
        if let Some(under) = under.filter(|cell| cell.text() == " ") {
            let background = under.style.bg;
            self.put(x, y, " ", style.bg(background));
        }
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

    /// Lays the colour `[red, green, blue, alpha]` over every visible cell of the node: the text
    /// stays, its colour and the background under it are mixed with the shade. An alpha of 255
    /// leaves blanks on the shade. [`Color::Default`] is not known here and stays as it is.
    pub fn shade(&mut self, shade: [u8; 4]) {
        let [red, green, blue, alpha] = shade;
        if alpha == u8::MAX {
            let (w, h) = (self.rect.w, self.rect.h);
            return self.fill(0, 0, w, h, Style::new().bg(Color::Rgb(red, green, blue)));
        }
        let mixed = |color: Color| match color.to_rgb() {
            Some(under) => {
                let over = [red, green, blue].map(u32::from);
                let under = [under.0, under.1, under.2].map(u32::from);
                let alpha = u32::from(alpha);
                let [r, g, b] = [0, 1, 2]
                    .map(|at| ((over[at] * alpha + under[at] * (255 - alpha) + 127) / 255) as u8);
                Color::Rgb(r, g, b)
            }
            None => color,
        };
        let area = self.visible;
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                let Some(cell) = self.grid.cell(to_u16(x), to_u16(y)) else {
                    continue;
                };
                // The second half of a wide character is written with its first.
                if cell.text().is_empty() {
                    continue;
                }
                let text = cell.text().to_string();
                let mut style = cell.style;
                style.fg = mixed(style.fg);
                style.bg = mixed(style.bg);
                self.grid.put_in(x, y, &text, style, 0, u16::MAX);
            }
        }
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
    paint_body(node, base, tree.options, grid);
    for &child in &node.children {
        paint_node(tree, child, base, grid);
    }
}

fn paint_body(node: &LNode, base: Style, options: LayoutOptions, grid: &mut Grid) {
    match &node.body {
        Body::Plain => {}
        Body::Text { rows, align } => {
            let mut canvas = Canvas::new(grid, node.content, node.clip, base);
            paint_rows(&mut canvas, rows, *align, options.clear_blanks);
        }
        Body::Table(table) => {
            let mut canvas = Canvas::new(grid, node.content, node.clip, base);
            paint_grid(&mut canvas, table);
            let clip = node.clip.intersect(&node.content);
            let mut y = node.content.y + 1;
            for (row, &h) in table.cells.iter().zip(&table.heights) {
                let mut x = node.content.x + 1;
                for (cell, &w) in row.iter().zip(&table.columns) {
                    let mut canvas = Canvas::new(grid, Rect { x, y, w, h }, clip, base);
                    paint_rows(&mut canvas, cell, TextAlign::Left, options.clear_blanks);
                    x += w + 1;
                }
                y += h + 1;
            }
        }
        Body::Frame {
            border,
            style,
            title,
        } => {
            let mut canvas = Canvas::new(grid, node.rect, node.clip, base);
            let width: usize = title.iter().map(Span::width).sum();
            let left_out = options.whole_titles && width as i32 > node.rect.w - 4;
            let title: &[Span] = if left_out { &[] } else { title };
            paint_frame(&mut canvas, *border, *style, title);
        }
        Body::Scroll {
            metrics,
            bar: Some(bar),
            ..
        } => {
            let mut canvas = Canvas::new(grid, bar.track, node.clip, base);
            let paint_bar = match options.bar_arrows {
                true => paint_half_cell_bar,
                false => paint_scrollbar,
            };
            paint_bar(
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

/// `clear_blanks`: a blank of a span without a background leaves a letter under it as it is
/// ([`LayoutOptions::clear_blanks`](crate::layout::LayoutOptions::clear_blanks)).
fn paint_rows(canvas: &mut Canvas<'_>, rows: &[Line], align: TextAlign, clear_blanks: bool) {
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
            if clear_blanks && span.style.bg == Color::Default {
                for (cluster, cells) in grapheme_cells(&span.text) {
                    if cluster == " " {
                        canvas.put_clear_blank(x, y, span.style);
                    } else {
                        canvas.put(x, y, cluster, span.style);
                    }
                    x += cells as i32;
                }
                continue;
            }
            canvas.put(x, y, &span.text, span.style);
            x += span.width() as i32;
        }
    }
}

/// The lines of a table: around it, between its columns and between its rows.
fn paint_grid(canvas: &mut Canvas<'_>, table: &TableGrid) {
    // Left end, line, crossing and right end of the upper edge, a line between rows, the lower edge.
    let edges = [
        ["\u{250c}", "\u{2500}", "\u{252c}", "\u{2510}"],
        ["\u{251c}", "\u{2500}", "\u{253c}", "\u{2524}"],
        ["\u{2514}", "\u{2500}", "\u{2534}", "\u{2518}"],
    ];
    let row = |[left, line, crossing, right]: [&str; 4]| {
        let columns = table
            .columns
            .iter()
            .map(|&width| line.repeat(width as usize));
        let columns: Vec<String> = columns.collect();
        format!("{left}{}{right}", columns.join(crossing))
    };
    let [upper, between, lower] = edges.map(row);
    let last = table.heights.len();
    let mut y = 0;
    canvas.put(0, y, &upper, table.line);
    for (at, height) in table.heights.iter().enumerate() {
        for y in y + 1..=y + height {
            let mut x = 0;
            canvas.put(x, y, "\u{2502}", table.line);
            for width in &table.columns {
                x += width + 1;
                canvas.put(x, y, "\u{2502}", table.line);
            }
        }
        y += height + 1;
        let edge = if at + 1 == last { &lower } else { &between };
        canvas.put(0, y, edge, table.line);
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

/// The bar of [`LayoutOptions::bar_arrows`]. The arrows are white on what is under them; in a box
/// without them ([`Node::bar_without_arrows`](crate::node::Node::bar_without_arrows)) the track has
/// their two rows as well. The thumb is at least half a cell high.
fn paint_half_cell_bar(
    canvas: &mut Canvas<'_>,
    bar: &ScrollBar,
    content: usize,
    viewport: usize,
    offset: usize,
) {
    let height = bar.track.h.max(0);
    let top = i32::from(bar.arrows);
    let track = (height - 2 * top).max(1);
    canvas.fill(0, top, 1, track, bar.track_style);
    let halves = track as usize * 2;
    let range = content.saturating_sub(viewport).max(1);
    let page = viewport.min(range);
    let thumb = (halves * page / (range + page)).clamp(1, halves);
    let start = ((halves - thumb) * offset * 2 + range) / (range * 2);
    let covered = start..start + thumb;
    for row in 0..track {
        let upper = row as usize * 2;
        let glyph = match (covered.contains(&upper), covered.contains(&(upper + 1))) {
            (true, true) => "\u{2588}",
            (true, false) => "\u{2580}",
            (false, true) => "\u{2584}",
            (false, false) => continue,
        };
        canvas.put(0, row + top, glyph, bar.track_style.patch(bar.thumb_style));
    }
    if bar.arrows {
        let arrow = Style::new().fg(Color::Rgb(255, 255, 255));
        canvas.put(0, 0, "\u{25b2}", arrow);
        canvas.put(0, height - 1, "\u{25bc}", arrow);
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
    use crate::cell::Attrs;
    use crate::layout::{layout, layout_with};
    use crate::node::{Align, Justify, Node, NodeId, Size};
    use crate::widgets::scroll::ScrollState;
    use crate::wrap::WrapMode;

    const OVERLAY_RECORD: &str = include_str!("../../../lanes/t18/overlay_probe.out");

    fn numbers<T: std::str::FromStr>(list: &str) -> Vec<T> {
        let words = list.split(' ');
        words.map(|word| word.parse().ok().unwrap()).collect()
    }

    /// The `stack` lines of lanes/t18/overlay_probe.out: a box over a whole row, with a child of 42
    /// columns at its right end, on screens wider and narrower than that: every rectangle, and
    /// every row painted.
    #[test]
    fn a_box_over_the_whole_screen_is_placed_and_painted_as_recorded() {
        let id = NodeId;
        let (mut screens, mut unequal) = (0, Vec::new());
        for line in OVERLAY_RECORD.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let ["stack", size, child_height, rects, rows] = fields[..] else {
                continue;
            };
            let size: Vec<u16> = numbers(size);
            let text = |n: usize| {
                let text = format!("u{n} {}", "under ".repeat(12));
                let node = Node::label(text, Style::new());
                node.wrap(WrapMode::NoWrap).h(1)
            };
            let main = Node::column((0..6).map(text).collect()).pad(1);
            let main = main.flex(1).min_width(24).id(id(1));
            let opaque = Style::new().bg(Color::rgb(32, 32, 32));
            let label = Node::label("side bar", Style::new()).h(1);
            let child = Node::column(vec![label]).pad(1).w(42).fill(opaque);
            let child = match child_height {
                "100%" => child,
                cells => child.h(cells.parse().unwrap()),
            };
            let above = Node::row(vec![child.id(id(3))]).justify(Justify::End);
            let shade = Node::custom(|canvas| canvas.shade([0, 0, 0, 70]));
            let root = Node::stack(vec![
                Node::row(vec![main]).id(id(0)),
                shade,
                above.id(id(2)),
            ]);
            let options = LayoutOptions {
                exact_shares: true,
                clear_blanks: true,
                ..LayoutOptions::default()
            };
            let tree = layout_with(&root, Rect::from_size(size[0], size[1]), options);
            let mut grid = Grid::new(size[0], size[1]);
            paint(&tree, &mut grid);
            let placed = (0..4).map(|n| {
                let node = tree.nodes().iter().find(|node| node.id == Some(id(n)));
                let rect = node.unwrap().rect;
                format!("{} {} {} {}", rect.x, rect.y, rect.w, rect.h)
            });
            let placed = placed.collect::<Vec<_>>().join(";");
            let painted = grid.text_lines().join(";");
            screens += 1;
            if (placed.as_str(), painted.as_str()) != (rects, rows) {
                unequal.push(format!("{line}\n  {placed}\n  {painted}"));
            }
        }
        let count = unequal.len();
        unequal.truncate(6);
        assert_eq!((screens, count), (64, 0), "{}", unequal.join("\n"));
    }

    /// Every cell of lanes/t18/blank_attributes_probe.out: the text "a b c" in six sets of
    /// attributes over nothing, over letters and over an underlined blank, with and without a
    /// background behind both.
    #[test]
    fn a_clear_blank_gives_its_attributes_to_a_blank_as_recorded() {
        let style_of = |hex: u32, attributes: &str| {
            let bits: u32 = attributes.parse().unwrap();
            let known = [
                (1, Attrs::BOLD),
                (4, Attrs::ITALIC),
                (8, Attrs::UNDERLINE),
                (128, Attrs::STRIKE),
            ];
            let set = known.iter().filter(|(bit, _)| bits & bit != 0);
            set.fold(Style::new().fg(Color::from_hex(hex)), |style, (_, own)| {
                style.with_attrs(*own)
            })
        };
        let color = |list: &str| -> Color {
            let parts: Vec<u8> = list.split(' ').map(|part| part.parse().unwrap()).collect();
            match parts[3] {
                0 => Color::Default,
                _ => Color::rgb(parts[0], parts[1], parts[2]),
            }
        };
        let record = include_str!("../../../lanes/t18/blank_attributes_probe.out");
        let (mut cells, mut unequal) = (0, Vec::new());
        for line in record.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let ["blank", background, under, under_attributes, attributes] = fields[..5] else {
                panic!("{line}");
            };
            let mut layers = Vec::new();
            if under != "-" {
                layers.push(Node::label(under, style_of(0xa1_b2_c3, under_attributes)));
            }
            layers.push(Node::label("a b c", style_of(0xff_d0_80, attributes)));
            let mut root = Node::stack(layers);
            if background != "-" {
                root = root.fill(Style::new().bg(Color::from_hex(0x10_14_18)));
            }
            let options = LayoutOptions {
                clear_blanks: true,
                ..LayoutOptions::default()
            };
            let mut grid = Grid::new(5, 1);
            paint(
                &layout_with(&root, Rect::from_size(5, 1), options),
                &mut grid,
            );
            for (cell, recorded) in grid.row(0).iter().zip(&fields[5..]) {
                let recorded: Vec<&str> = recorded.split(',').collect();
                let expected = style_of(0, recorded[3])
                    .fg(color(recorded[1]))
                    .bg(color(recorded[2]));
                cells += 1;
                if (cell.text(), cell.style) != (recorded[0], expected) {
                    unequal.push(format!("{line}\n  {cell:?}"));
                }
            }
        }
        let count = unequal.len();
        unequal.truncate(5);
        assert_eq!((cells, count), (240, 0), "{}", unequal.join("\n"));
    }

    /// The `shade` lines of [`OVERLAY_RECORD`]: 23 shades over five pairs of colours, the colours of a
    /// letter and of a blank afterwards. The colour of a blank's text is not compared, it shows
    /// nothing.
    #[test]
    fn a_shade_mixes_with_what_is_under_it_as_recorded() {
        let (mut shades, mut unequal) = (0, Vec::new());
        for line in OVERLAY_RECORD.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let [
                "shade",
                shade,
                fg,
                bg,
                letter,
                letter_fg,
                letter_bg,
                _,
                _,
                blank_bg,
            ] = fields[..]
            else {
                continue;
            };
            let color = |list: &str| {
                let list: Vec<u8> = numbers(list);
                assert_eq!(list[3], 255);
                Color::rgb(list[0], list[1], list[2])
            };
            let shade: [u8; 4] = numbers(shade).try_into().unwrap();
            let root = Node::stack(vec![
                Node::label("a", Style::new().fg(color(fg))),
                Node::custom(move |canvas| canvas.shade(shade)),
            ]);
            let grid = render(&root.fill(Style::new().bg(color(bg))), 3, 1);
            let (first, last) = (&grid.row(0)[0], &grid.row(0)[2]);
            shades += 1;
            let mut equal = first.style.bg == color(letter_bg) && last.style.bg == color(blank_bg);
            equal &= match letter.starts_with("\"a") {
                true => first.text() == "a" && first.style.fg == color(letter_fg),
                false => first.text() == " ",
            };
            if !equal {
                unequal.push(format!("{line}\n  {:?} {:?}", first.style, last.style));
            }
        }
        let count = unequal.len();
        unequal.truncate(6);
        assert_eq!((shades, count), (115, 0), "{}", unequal.join("\n"));
    }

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
