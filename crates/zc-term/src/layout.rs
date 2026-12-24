//! Single-pass flexbox-like layout of a [`Node`] tree.
//!
//! [`layout`] gives the root the whole area and distributes space down the tree:
//!
//! * Main axis of a row (width) or column (height): `Fixed` and `Percent` children first, `Fit`
//!   children take their measured size, `Flex` children share what is left in proportion to their
//!   weights (largest-remainder rounding, so the sizes add up exactly; a child that would break its
//!   min or max is frozen at the limit and the rest is shared again). When the total is too large,
//!   `Fit` children shrink down to their minimum. Without a flex child, `justify` places the
//!   group in the leftover space.
//! * Cross axis: `Fixed` and `Percent` as given, `Flex` fills, `Fit` takes its measured size, or
//!   fills when the container's `align` is `Stretch`. `align` and `align_self` place a child that
//!   is smaller than the container.
//! * `Fit` is measured bottom-up: a text node's width is its widest hard row, its height the
//!   wrapped row count at the width it was given; a container adds up (main axis) or takes the
//!   maximum (cross axis) of its children, plus gaps, padding and frame. Results are memoised per
//!   node and width, so each text node is wrapped once per width however deep the tree is.
//! * A child never extends beyond its parent's content area (it is cut to fit). Min and max
//!   constraints are applied last to every size.
//! * A scroll node lays its child out as tall as it needs at the viewport width and shifts it up
//!   by the offset. Nodes that end up entirely outside the visible area are recorded with their
//!   rectangle but their content is not laid out.
//!
//! The root fills `area` whatever its own sizes say. The result owns everything painting needs, so
//! the [`Node`] tree can be dropped after [`layout`] returns.

use std::collections::HashMap;
use std::rc::Rc;

use crate::cell::Style;
use crate::node::{
    Align, Border, Edges, Justify, Kind, Node, NodeId, Painter, Rect, Size, TableBody, TextAlign,
    TextBody,
};
use crate::widgets::scroll::ScrollMetrics;
use crate::wrap::{
    Line, Span, WrapMode, WrapOptions, natural_width, natural_width_with_fixed_tabs,
    truncate_middle_with_dots, truncate_spans, wrap_line, wrap_line_with_fixed_tabs,
};

/// What a laid-out node paints.
#[derive(Clone, Debug)]
pub enum Body {
    /// Nothing of its own (rows, columns, stacks, spacers, and nodes outside the visible area).
    Plain,
    /// Wrapped rows of text.
    Text {
        /// The rows, already wrapped to the node's content width.
        rows: Rc<Vec<Line>>,
        /// Placement of each row inside the content width.
        align: TextAlign,
    },
    /// Cells in a grid of lines.
    Table(Rc<TableGrid>),
    /// A frame (possibly [`Border::None`]) with a title.
    Frame {
        /// The frame glyph set.
        border: Border,
        /// Style of the frame and the title.
        style: Style,
        /// Title text for the top edge.
        title: Vec<Span>,
    },
    /// A scrolling viewport.
    Scroll {
        /// The measured sizes.
        metrics: ScrollMetrics,
        /// The viewport rectangle (the node's content area).
        viewport: Rect,
        /// The scrollbar, when shown.
        bar: Option<ScrollBar>,
    },
    /// A callback painter.
    Custom(Painter),
}

/// A table laid out for one width: lines of one cell around and between columns and rows.
#[derive(Clone, Debug, PartialEq)]
pub struct TableGrid {
    /// Width of every column, without the lines.
    pub columns: Vec<i32>,
    /// Height of every row, without the lines.
    pub heights: Vec<i32>,
    /// The cells of every row, wrapped to their column.
    pub cells: Vec<Vec<Vec<Line>>>,
    /// Style of the lines.
    pub line: Style,
}

impl TableGrid {
    /// Cells from the left edge to the right one, lines included; it may be more than there is.
    pub fn width(&self) -> i32 {
        self.columns.iter().sum::<i32>() + self.columns.len() as i32 + 1
    }

    /// Rows from the upper edge to the lower one, lines included.
    pub fn height(&self) -> i32 {
        self.heights.iter().sum::<i32>() + self.heights.len() as i32 + 1
    }
}

/// The widths of the columns of a table: `natural` holds what each needs unwrapped, `room` is what
/// all of them have together. What is left over goes to all alike, the first ones get the rest; what
/// is missing is taken in proportion to what each column can give, down to two cells (one, when two
/// for each do not fit).
fn column_widths(natural: &[i32], room: i32) -> Vec<i32> {
    let count = natural.len() as i32;
    let total: i32 = natural.iter().sum();
    if total <= room {
        let (each, rest) = ((room - total) / count, (room - total) % count);
        let wider = |(at, width): (usize, &i32)| width + each + i32::from((at as i32) < rest);
        return natural.iter().enumerate().map(wider).collect();
    }
    let mut least: Vec<i32> = natural.iter().map(|&width| width.min(2)).collect();
    if least.iter().sum::<i32>() > room {
        least = vec![1; natural.len()];
    }
    let gives: Vec<i32> = natural.iter().zip(&least).map(|(w, l)| w - l).collect();
    let all: i32 = gives.iter().sum();
    let over = total - room.max(least.iter().sum());
    if all <= 0 || over <= 0 {
        return natural.to_vec();
    }
    let exact = |gives: i32| f64::from(gives) / f64::from(all) * f64::from(over);
    let mut taken: Vec<i32> = gives
        .iter()
        .map(|&one| (exact(one).floor() as i32).min(one))
        .collect();
    let mut fractions: Vec<f64> = gives
        .iter()
        .zip(&taken)
        .map(|(&one, &whole)| exact(one) - f64::from(whole))
        .collect();
    for _ in taken.iter().sum::<i32>()..over {
        let mut best: Option<usize> = None;
        for at in 0..gives.len() {
            let more = best.is_none_or(|best| fractions[at] > fractions[best]);
            if gives[at] > taken[at] && more {
                best = Some(at);
            }
        }
        let Some(best) = best else {
            break;
        };
        taken[best] += 1;
        fractions[best] = 0.0;
    }
    natural.iter().zip(taken).map(|(w, t)| w - t).collect()
}

/// A scrollbar to paint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollBar {
    /// The one-column track.
    pub track: Rect,
    /// Style of the track glyphs.
    pub track_style: Style,
    /// Style of the thumb glyphs.
    pub thumb_style: Style,
    /// Whether the bar of [`LayoutOptions::bar_arrows`] has its arrows.
    pub arrows: bool,
}

/// One laid-out node.
#[derive(Clone, Debug)]
pub struct LNode {
    /// The node's rectangle in screen coordinates (may lie partly or wholly off screen inside a
    /// scrolled viewport).
    pub rect: Rect,
    /// The area the node may paint in: its ancestors' content areas intersected.
    pub clip: Rect,
    /// The rectangle inside frame and padding, where children live.
    pub content: Rect,
    /// The identifier from [`Node::id`].
    pub id: Option<NodeId>,
    /// Index of the parent in [`LayoutTree::nodes`].
    pub parent: Option<usize>,
    /// Indices of the children in [`LayoutTree::nodes`], in paint order.
    pub children: Vec<usize>,
    /// Background painted over the whole rectangle first.
    pub fill: Option<Style>,
    /// What the node paints itself.
    pub body: Body,
}

/// The result of [`layout`]: every node's rectangle, in pre-order (the root is index 0).
#[derive(Clone, Debug)]
pub struct LayoutTree {
    nodes: Vec<LNode>,
    /// What the tree was laid out with: `paint` reads the options that concern it.
    pub(crate) options: LayoutOptions,
}

impl LayoutTree {
    /// All nodes in pre-order.
    pub fn nodes(&self) -> &[LNode] {
        &self.nodes
    }

    /// Number of nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// True for a tree without nodes (never the result of [`layout`]).
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The root node.
    pub fn root(&self) -> Option<&LNode> {
        self.nodes.first()
    }

    /// The rectangle of the first node (in tree order) with this id.
    pub fn rect_of(&self, id: NodeId) -> Option<Rect> {
        self.nodes
            .iter()
            .find(|node| node.id == Some(id))
            .map(|node| node.rect)
    }

    /// The measured sizes of the scroll node with this id (give them to
    /// `ScrollState::apply_metrics`).
    pub fn scroll_metrics(&self, id: NodeId) -> Option<ScrollMetrics> {
        self.nodes
            .iter()
            .find_map(|node| match (&node.body, node.id) {
                (Body::Scroll { metrics, .. }, Some(found)) if found == id => Some(*metrics),
                _ => None,
            })
    }

    /// The id of the innermost scroll node under the cell `(x, y)`, for routing the wheel.
    pub fn scroll_at(&self, x: u16, y: u16) -> Option<NodeId> {
        if self.nodes.is_empty() {
            return None;
        }
        self.scroll_at_node(0, i32::from(x), i32::from(y))
    }

    fn scroll_at_node(&self, index: usize, x: i32, y: i32) -> Option<NodeId> {
        let node = &self.nodes[index];
        if !node.rect.intersect(&node.clip).contains(x, y) {
            return None;
        }
        for &child in node.children.iter().rev() {
            if let Some(found) = self.scroll_at_node(child, x, y) {
                return Some(found);
            }
        }
        match node.body {
            Body::Scroll { .. } => node.id,
            _ => None,
        }
    }

    fn hit(&self, index: usize, x: i32, y: i32) -> Option<NodeId> {
        let node = &self.nodes[index];
        if !node.rect.intersect(&node.clip).contains(x, y) {
            return None;
        }
        for &child in node.children.iter().rev() {
            if let Some(found) = self.hit(child, x, y) {
                return Some(found);
            }
        }
        node.id
    }
}

/// The id of the topmost node with an id under the cell `(x, y)`: the deepest node that contains
/// the cell and is visible there (not clipped by a scroll viewport or a parent), later siblings
/// before earlier ones, else the nearest ancestor with an id.
pub fn hit_test(tree: &LayoutTree, x: u16, y: u16) -> Option<NodeId> {
    if tree.nodes.is_empty() {
        return None;
    }
    tree.hit(0, i32::from(x), i32::from(y))
}

/// Lays `root` out in `area`.
pub fn layout(root: &Node, area: Rect) -> LayoutTree {
    layout_with(root, area, LayoutOptions::default())
}

/// Rules of [`layout_with`] that differ from those of [`layout`]; all are off by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutOptions {
    /// Text of [`WrapMode::Word`] is wrapped by [`WrapMode::WordOrMark`].
    pub break_after_marks: bool,
    /// Sizes are shared in fractions of a cell and rounded last, by the flexbox rules:
    ///
    /// * A flex child starts from the size of its content, not from nothing, and takes its share
    ///   of the free space on top. On the cross axis `Flex` says nothing.
    /// * When the total is too large, every child without a fixed size on either axis gives up
    ///   space in proportion to its size, down to its minimum. What is still too large runs over
    ///   the end of the box, also over its padding, and is not cut.
    /// * A text that is not stretched is as wide as its widest wrapped row.
    /// * Every node is at least one cell wide and high, so nodes without space lie on each other;
    ///   the later one is painted over the earlier one.
    pub exact_shares: bool,
    /// A blank of a text without a background of its own leaves a letter under it as it is when the
    /// tree is painted, and gives a blank under it its colour and attributes but no background;
    /// without this the blank is written.
    pub clear_blanks: bool,
    /// A scrollbar has an arrow at each end, and between them a thumb that is measured in half
    /// cells on the background of the track's style.
    pub bar_arrows: bool,
    /// The title of a frame that is wider than the frame less four columns is left out; without
    /// this it is cut.
    pub whole_titles: bool,
    /// With [`exact_shares`](Self::exact_shares): a node of weight 0 ([`Size::Flex`] of 0) keeps
    /// the size of its content when space is missing; without this it gives up its share.
    pub flex_none: bool,
    /// A row of a text with [`Node::ellipsis`] that is too wide is cut in the middle, by
    /// [`truncate_middle`](crate::wrap::truncate_middle); without this its end is cut.
    pub middle_cut: bool,
    /// When it is not 0: every tab of a text takes this many columns, wherever it stands; without
    /// this it reaches to the next stop of [`Node::tab_width`].
    pub fixed_tabs: usize,
}

/// [`layout`] with explicit options.
pub fn layout_with(root: &Node, area: Rect, options: LayoutOptions) -> LayoutTree {
    let mut ctx = Ctx {
        break_after_marks: options.break_after_marks,
        middle_cut: options.middle_cut,
        fixed_tabs: options.fixed_tabs,
        ..Ctx::default()
    };
    if !options.exact_shares {
        ctx.place(root, area, area, None);
        return LayoutTree {
            nodes: ctx.nodes,
            options,
        };
    }
    let mut shares = Shares {
        ctx,
        flex_none: options.flex_none,
        sizes: HashMap::new(),
        texts: HashMap::new(),
    };
    let room = [Room::Exact(area.w as f32), Room::Exact(area.h as f32)];
    let placed = shares.measure(root, room, true);
    let spot = Spot {
        offset: [0.0; 2],
        origin: [0.0; 2],
        parent: [area.x, area.y],
        clip: area,
        index: None,
    };
    shares.emit(root, &placed, spot);
    LayoutTree {
        nodes: shares.ctx.nodes,
        options,
    }
}

#[derive(Clone, Copy)]
struct MainItem {
    spec: Size,
    natural: i32,
    min: i32,
    max: i32,
}

fn clamp_to(value: i32, min: i32, max: i32) -> i32 {
    value.clamp(min, max.max(min))
}

fn weight(spec: Size) -> i64 {
    match spec {
        Size::Flex(g) => i64::from(g),
        _ => 0,
    }
}

/// Splits `avail` cells along one axis between `items` separated by `gap`.
fn distribute(items: &[MainItem], avail: i32, gap: i32) -> Vec<i32> {
    let count = items.len();
    if count == 0 {
        return Vec::new();
    }
    let gaps = gap * (count as i32 - 1);
    let space = (avail - gaps).max(0);
    let mut sizes = vec![0i32; count];
    let mut active: Vec<usize> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        sizes[i] = match item.spec {
            Size::Fixed(v) => clamp_to(i32::from(v), item.min, item.max),
            Size::Percent(p) => clamp_to(avail * i32::from(p) / 100, item.min, item.max),
            Size::Fit => clamp_to(item.natural, item.min, item.max),
            Size::Flex(_) => {
                active.push(i);
                0
            }
        };
    }
    let fixed_total: i32 = sizes.iter().sum();
    let mut free = (space - fixed_total).max(0);
    while !active.is_empty() {
        let total_weight: i64 = active.iter().map(|&i| weight(items[i].spec)).sum();
        if total_weight == 0 {
            for &i in &active {
                sizes[i] = clamp_to(0, items[i].min, items[i].max);
            }
            break;
        }
        let shares = share_out(
            free,
            &active
                .iter()
                .map(|&i| weight(items[i].spec))
                .collect::<Vec<_>>(),
        );
        let mut frozen: Vec<usize> = Vec::new();
        for (slot, &i) in active.iter().enumerate() {
            let clamped = clamp_to(shares[slot], items[i].min, items[i].max);
            if clamped != shares[slot] {
                sizes[i] = clamped;
                frozen.push(i);
            }
        }
        if frozen.is_empty() {
            for (slot, &i) in active.iter().enumerate() {
                sizes[i] = shares[slot];
            }
            break;
        }
        free = (free - frozen.iter().map(|&i| sizes[i]).sum::<i32>()).max(0);
        active.retain(|i| !frozen.contains(i));
    }
    let over = sizes.iter().sum::<i32>() - space;
    if over > 0 {
        shrink_fit(items, &mut sizes, over);
    }
    sizes
}

/// Splits `total` cells by integer weights with the largest-remainder method.
fn share_out(total: i32, weights: &[i64]) -> Vec<i32> {
    let sum: i64 = weights.iter().sum();
    if sum == 0 {
        return vec![0; weights.len()];
    }
    let total = i64::from(total);
    let mut shares: Vec<i64> = weights.iter().map(|w| total * w / sum).collect();
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by(|&a, &b| {
        let ra = total * weights[a] % sum;
        let rb = total * weights[b] % sum;
        rb.cmp(&ra).then(a.cmp(&b))
    });
    let mut left = total - shares.iter().sum::<i64>();
    for &i in &order {
        if left == 0 {
            break;
        }
        if weights[i] > 0 {
            shares[i] += 1;
            left -= 1;
        }
    }
    shares.into_iter().map(|s| s as i32).collect()
}

/// Takes `over` cells away from the `Fit` items, in proportion to what each can give up.
fn shrink_fit(items: &[MainItem], sizes: &mut [i32], over: i32) {
    let room: Vec<i64> = items
        .iter()
        .zip(sizes.iter())
        .map(|(item, &size)| {
            if item.spec == Size::Fit {
                i64::from((size - item.min).max(0))
            } else {
                0
            }
        })
        .collect();
    let total: i64 = room.iter().sum();
    if total == 0 {
        return;
    }
    let take = i64::from(over).min(total);
    let mut cuts: Vec<i64> = room.iter().map(|r| take * r / total).collect();
    let mut left = take - cuts.iter().sum::<i64>();
    for i in 0..cuts.len() {
        if left == 0 {
            break;
        }
        if cuts[i] < room[i] {
            cuts[i] += 1;
            left -= 1;
        }
    }
    for (size, cut) in sizes.iter_mut().zip(cuts) {
        *size -= cut as i32;
    }
}

/// Size and offset of a child on the cross axis of a container.
fn cross(spec: Size, avail: i32, natural: i32, align: Align, min: i32, max: i32) -> (i32, i32) {
    let avail = avail.max(0);
    let raw = match spec {
        Size::Fixed(v) => i32::from(v),
        Size::Percent(p) => avail * i32::from(p) / 100,
        Size::Flex(_) => avail,
        Size::Fit if align == Align::Stretch => avail,
        Size::Fit => natural,
    };
    let size = clamp_to(raw, min, max).min(avail);
    let offset = match align {
        Align::Center => (avail - size) / 2,
        Align::End => avail - size,
        _ => 0,
    };
    (size, offset)
}

fn frame_thickness(node: &Node) -> i32 {
    match &node.kind {
        Kind::Boxed(body) => body.border.thickness(),
        _ => 0,
    }
}

fn extras_w(node: &Node) -> i32 {
    node.padding.horizontal() + 2 * frame_thickness(node)
}

fn extras_h(node: &Node) -> i32 {
    node.padding.vertical() + 2 * frame_thickness(node)
}

fn min_w(node: &Node) -> i32 {
    i32::from(node.min_width)
}

fn max_w(node: &Node) -> i32 {
    i32::from(node.max_width)
}

fn min_h(node: &Node) -> i32 {
    i32::from(node.min_height)
}

fn max_h(node: &Node) -> i32 {
    i32::from(node.max_height)
}

fn text_options(body: &TextBody) -> WrapOptions {
    WrapOptions {
        mode: body.wrap,
        tab_width: body.tab_width,
        trim_wrapped: true,
    }
}

/// The horizontal alignment that applies on the cross axis of `parent` to `child`.
fn align_of(parent: &Node, child: &Node) -> Align {
    child.align_self.unwrap_or(parent.align)
}

/// Vertical placement of a stack or box child, from the container's `justify`.
fn vertical_align(justify: Justify) -> Align {
    match justify {
        Justify::Start | Justify::SpaceBetween => Align::Stretch,
        Justify::Center => Align::Center,
        Justify::End => Align::End,
    }
}

/// Distance between the tab stops in a table without [`LayoutOptions::fixed_tabs`].
const TABLE_TABS: usize = 4;

#[derive(Default)]
struct Ctx {
    nodes: Vec<LNode>,
    widths: HashMap<usize, i32>,
    heights: HashMap<(usize, i32), i32>,
    wraps: HashMap<(usize, i32), Rc<Vec<Line>>>,
    grids: HashMap<(usize, i32), Rc<TableGrid>>,
    break_after_marks: bool,
    middle_cut: bool,
    fixed_tabs: usize,
}

fn key(node: &Node) -> usize {
    node as *const Node as usize
}

impl Ctx {
    // ---- measuring ----

    /// The rows of one line of text under the options of this layout.
    fn wrapped(&self, line: &Line, cols: usize, mut opts: WrapOptions) -> Vec<Line> {
        if self.break_after_marks && opts.mode == WrapMode::Word {
            opts.mode = WrapMode::WordOrMark;
        }
        if self.fixed_tabs > 0 {
            opts.tab_width = self.fixed_tabs;
        }
        match self.fixed_tabs {
            0 => wrap_line(line, cols, &opts),
            _ => wrap_line_with_fixed_tabs(line, cols, &opts),
        }
    }

    /// The width of one line of text that is not wrapped.
    fn line_width(&self, line: &Line, tab_width: usize) -> i32 {
        let width = match self.fixed_tabs {
            0 => natural_width(&line.spans, tab_width),
            cols => natural_width_with_fixed_tabs(&line.spans, cols),
        };
        width as i32
    }

    /// The table in a content width; without a width every column is as wide as its widest cell.
    fn table_grid(&mut self, node: &Node, body: &TableBody, width: Option<i32>) -> Rc<TableGrid> {
        let memo = (key(node), width.unwrap_or(i32::MAX));
        if let Some(grid) = self.grids.get(&memo) {
            return grid.clone();
        }
        let count = body.rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut columns = vec![1; count];
        for row in &body.rows {
            for (column, cell) in columns.iter_mut().zip(row) {
                *column = self.line_width(cell, TABLE_TABS).max(*column);
            }
        }
        if let Some(width) = width
            && count > 0
        {
            columns = column_widths(&columns, (width - count as i32 - 1).max(1));
        }
        let opts = WrapOptions {
            mode: WrapMode::Word,
            tab_width: TABLE_TABS,
            trim_wrapped: true,
        };
        let wrapped = |(cell, &cols): (&Line, &i32)| self.wrapped(cell, cols as usize, opts);
        let cells: Vec<Vec<Vec<Line>>> = body
            .rows
            .iter()
            .map(|row| row.iter().zip(&columns).map(wrapped).collect())
            .collect();
        let highest = |row: &Vec<Vec<Line>>| row.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let grid = Rc::new(TableGrid {
            heights: cells.iter().map(|row| highest(row) as i32).collect(),
            columns,
            cells,
            line: body.line,
        });
        self.grids.insert(memo, grid.clone());
        grid
    }

    /// Wrapped rows of a text node for a content width (no rows at width 0).
    fn text_rows(&mut self, node: &Node, body: &TextBody, width: i32) -> Rc<Vec<Line>> {
        if let Some(rows) = self.wraps.get(&(key(node), width)) {
            return rows.clone();
        }
        let rows: Vec<Line> = if width <= 0 {
            Vec::new()
        } else {
            let cols = width as usize;
            let opts = text_options(body);
            let wrapped = |line: &Line| self.wrapped(line, cols, opts);
            let mut rows: Vec<Line> = body.lines.iter().flat_map(wrapped).collect();
            if body.wrap == WrapMode::NoWrap && body.ellipsis {
                for row in &mut rows {
                    row.spans = match self.middle_cut {
                        true => truncate_middle_with_dots(&row.spans, cols, body.dots),
                        false => truncate_spans(&row.spans, cols),
                    };
                }
            }
            rows
        };
        let rows = Rc::new(rows);
        self.wraps.insert((key(node), width), rows.clone());
        rows
    }

    /// Outer width the node wants when nothing constrains it, before its min and max.
    fn content_w(&mut self, node: &Node) -> i32 {
        if let Some(&cached) = self.widths.get(&key(node)) {
            return cached;
        }
        let outer = match &node.kind {
            Kind::Row(children) => {
                let sum: i32 = children.iter().map(|c| self.pref_w(c)).sum();
                let gaps = i32::from(node.gap) * (children.len() as i32 - 1).max(0);
                extras_w(node) + sum + gaps
            }
            Kind::Column(children) | Kind::Stack(children) => {
                let widest = children.iter().map(|c| self.pref_w(c)).max().unwrap_or(0);
                extras_w(node) + widest
            }
            Kind::Text(body) => {
                let widest = body
                    .lines
                    .iter()
                    .map(|line| self.line_width(line, body.tab_width))
                    .max()
                    .unwrap_or(0);
                extras_w(node) + widest
            }
            Kind::Table(body) => extras_w(node) + self.table_grid(node, body, None).width(),
            Kind::Boxed(body) => {
                let inner = extras_w(node) + self.pref_w(&body.child);
                let title: usize = body.title.iter().map(Span::width).sum();
                if body.border != Border::None && title > 0 {
                    inner.max(title as i32 + 4)
                } else {
                    inner
                }
            }
            Kind::Scroll(body) => {
                let bar = i32::from(body.scrollbar.is_some());
                extras_w(node) + self.pref_w(&body.child) + bar
            }
            Kind::Spacer | Kind::Custom(_) => extras_w(node),
        };
        self.widths.insert(key(node), outer);
        outer
    }

    /// Outer width used when sizing a container around the node: its fixed width, else content.
    fn pref_w(&mut self, node: &Node) -> i32 {
        let raw = match node.width {
            Size::Fixed(v) => i32::from(v),
            _ => self.content_w(node),
        };
        clamp_to(raw, min_w(node), max_w(node))
    }

    /// Content width of the node bounded by its min and max (the `Fit` size).
    fn natural_w(&mut self, node: &Node) -> i32 {
        let raw = self.content_w(node);
        clamp_to(raw, min_w(node), max_w(node))
    }

    /// Outer height of the node for the outer width `width`, before its min and max.
    fn content_h(&mut self, node: &Node, width: i32) -> i32 {
        if let Some(&cached) = self.heights.get(&(key(node), width)) {
            return cached;
        }
        let inner_w = (width - extras_w(node)).max(0);
        let inner = match &node.kind {
            Kind::Row(children) => {
                let widths = self.row_widths(node, children, inner_w);
                let mut tallest = 0;
                for (child, w) in children.iter().zip(widths) {
                    tallest = tallest.max(self.pref_h(child, w));
                }
                tallest
            }
            Kind::Column(children) => {
                let mut total = 0;
                for child in children {
                    let (cw, _) = self.child_cross_w(node, child, inner_w);
                    total += self.pref_h(child, cw);
                }
                total + i32::from(node.gap) * (children.len() as i32 - 1).max(0)
            }
            Kind::Stack(children) => {
                let mut tallest = 0;
                for child in children {
                    let (cw, _) = self.child_cross_w(node, child, inner_w);
                    tallest = tallest.max(self.pref_h(child, cw));
                }
                tallest
            }
            Kind::Text(body) => self.text_rows(node, body, inner_w).len() as i32,
            Kind::Table(body) => self.table_grid(node, body, Some(inner_w)).height(),
            Kind::Boxed(body) => {
                let (cw, _) = self.child_cross_w(node, &body.child, inner_w);
                self.pref_h(&body.child, cw)
            }
            Kind::Scroll(body) => {
                let (cw, _) = self.child_cross_w(node, &body.child, inner_w);
                self.pref_h(&body.child, cw)
            }
            Kind::Spacer | Kind::Custom(_) => 0,
        };
        let outer = inner + extras_h(node);
        self.heights.insert((key(node), width), outer);
        outer
    }

    /// Outer height used when sizing a container around the node.
    fn pref_h(&mut self, node: &Node, width: i32) -> i32 {
        let raw = match node.height {
            Size::Fixed(v) => i32::from(v),
            _ => self.content_h(node, width),
        };
        clamp_to(raw, min_h(node), max_h(node))
    }

    /// Content height of the node bounded by its min and max (the `Fit` size).
    fn natural_h(&mut self, node: &Node, width: i32) -> i32 {
        let raw = self.content_h(node, width);
        clamp_to(raw, min_h(node), max_h(node))
    }

    /// Width and horizontal offset of `child` in a container of content width `avail` that stacks
    /// along the vertical axis (column, box, scroll, stack).
    fn child_cross_w(&mut self, parent: &Node, child: &Node, avail: i32) -> (i32, i32) {
        let natural = self.natural_w(child);
        cross(
            child.width,
            avail,
            natural,
            align_of(parent, child),
            min_w(child),
            max_w(child),
        )
    }

    fn row_items(&mut self, children: &[Node]) -> Vec<MainItem> {
        children
            .iter()
            .map(|child| MainItem {
                spec: child.width,
                natural: self.natural_w(child),
                min: min_w(child),
                max: max_w(child),
            })
            .collect()
    }

    fn row_widths(&mut self, node: &Node, children: &[Node], inner_w: i32) -> Vec<i32> {
        let items = self.row_items(children);
        distribute(&items, inner_w, i32::from(node.gap))
    }

    fn column_items(&mut self, node: &Node, children: &[Node], inner_w: i32) -> Vec<MainItem> {
        children
            .iter()
            .map(|child| {
                let (cw, _) = self.child_cross_w(node, child, inner_w);
                MainItem {
                    spec: child.height,
                    natural: self.natural_h(child, cw),
                    min: min_h(child),
                    max: max_h(child),
                }
            })
            .collect()
    }

    // ---- placing ----

    fn place(&mut self, node: &Node, rect: Rect, clip: Rect, parent: Option<usize>) -> usize {
        let index = self.nodes.len();
        let frame = frame_thickness(node) as u16;
        let content = rect.inset(Edges::all(frame)).inset(node.padding);
        self.nodes.push(LNode {
            rect,
            clip,
            content,
            id: node.id,
            parent,
            children: Vec::new(),
            fill: node.fill,
            body: Body::Plain,
        });
        if rect.intersect(&clip).is_empty() {
            return index;
        }
        let child_clip = clip.intersect(&content);
        let mut children: Vec<usize> = Vec::new();
        match &node.kind {
            Kind::Row(list) => {
                self.place_row(node, list, content, child_clip, index, &mut children)
            }
            Kind::Column(list) => {
                self.place_column(node, list, content, child_clip, index, &mut children);
            }
            Kind::Stack(list) => {
                for child in list {
                    let child_index = self.place_stacked(node, child, content, child_clip, index);
                    children.push(child_index);
                }
            }
            Kind::Text(body) => {
                let rows = self.text_rows(node, body, content.w);
                self.nodes[index].body = Body::Text {
                    rows,
                    align: body.align,
                };
            }
            Kind::Table(body) => {
                let grid = self.table_grid(node, body, Some(content.w));
                self.nodes[index].body = Body::Table(grid);
            }
            Kind::Boxed(body) => {
                self.nodes[index].body = Body::Frame {
                    border: body.border,
                    style: body.border_style,
                    title: body.title.clone(),
                };
                let child_index = self.place_stacked(node, &body.child, content, child_clip, index);
                children.push(child_index);
            }
            Kind::Scroll(body) => {
                let child_index = self.place_scroll(node, body, content, child_clip, index);
                children.push(child_index);
            }
            Kind::Spacer => {}
            Kind::Custom(painter) => self.nodes[index].body = Body::Custom(painter.clone()),
        }
        self.nodes[index].children = children;
        index
    }

    fn place_row(
        &mut self,
        node: &Node,
        list: &[Node],
        content: Rect,
        clip: Rect,
        index: usize,
        out: &mut Vec<usize>,
    ) {
        let items = self.row_items(list);
        let gap = i32::from(node.gap);
        let sizes = distribute(&items, content.w, gap);
        let has_flex = items.iter().any(|item| matches!(item.spec, Size::Flex(_)));
        let (start, between) = justify_offsets(node.justify, content.w, gap, &sizes, has_flex);
        let mut x = content.x + start;
        for (i, child) in list.iter().enumerate() {
            let width = sizes[i].min((content.right() - x).max(0));
            let natural = self.natural_h(child, width);
            let (height, y_off) = cross(
                child.height,
                content.h,
                natural,
                align_of(node, child),
                min_h(child),
                max_h(child),
            );
            let rect = Rect {
                x,
                y: content.y + y_off,
                w: width,
                h: height,
            };
            out.push(self.place(child, rect, clip, Some(index)));
            x += width + gap + between.get(i).copied().unwrap_or(0);
        }
    }

    fn place_column(
        &mut self,
        node: &Node,
        list: &[Node],
        content: Rect,
        clip: Rect,
        index: usize,
        out: &mut Vec<usize>,
    ) {
        let items = self.column_items(node, list, content.w);
        let gap = i32::from(node.gap);
        let sizes = distribute(&items, content.h, gap);
        let has_flex = items.iter().any(|item| matches!(item.spec, Size::Flex(_)));
        let (start, between) = justify_offsets(node.justify, content.h, gap, &sizes, has_flex);
        let mut y = content.y + start;
        for (i, child) in list.iter().enumerate() {
            let height = sizes[i].min((content.bottom() - y).max(0));
            let (width, x_off) = self.child_cross_w(node, child, content.w);
            let rect = Rect {
                x: content.x + x_off,
                y,
                w: width,
                h: height,
            };
            out.push(self.place(child, rect, clip, Some(index)));
            y += height + gap + between.get(i).copied().unwrap_or(0);
        }
    }

    /// Places a child that has the whole content area to itself (stack layer, box child).
    fn place_stacked(
        &mut self,
        parent: &Node,
        child: &Node,
        content: Rect,
        clip: Rect,
        index: usize,
    ) -> usize {
        let (width, x_off) = self.child_cross_w(parent, child, content.w);
        let natural = self.natural_h(child, width);
        let valign = vertical_align(parent.justify);
        let (height, y_off) = cross(
            child.height,
            content.h,
            natural,
            valign,
            min_h(child),
            max_h(child),
        );
        let rect = Rect {
            x: content.x + x_off,
            y: content.y + y_off,
            w: width,
            h: height,
        };
        self.place(child, rect, clip, Some(index))
    }

    fn place_scroll(
        &mut self,
        node: &Node,
        body: &crate::node::ScrollBody,
        viewport: Rect,
        clip: Rect,
        index: usize,
    ) -> usize {
        let child = &*body.child;
        let mut avail_w = viewport.w;
        let (first_w, _) = self.child_cross_w(node, child, avail_w);
        let mut child_h = self.pref_h(child, first_w);
        let wants_bar = body.scrollbar.is_some();
        if wants_bar && child_h > viewport.h && viewport.w > 1 {
            avail_w = viewport.w - 1;
            let (narrow_w, _) = self.child_cross_w(node, child, avail_w);
            child_h = self.pref_h(child, narrow_w);
        }
        if matches!(child.height, Size::Flex(_)) {
            child_h = child_h.max(viewport.h);
        }
        let max_offset = (child_h - viewport.h).max(0);
        let offset = if body.follow_tail {
            max_offset
        } else {
            i32::try_from(body.offset)
                .unwrap_or(i32::MAX)
                .min(max_offset)
        };
        let (child_w, x_off) = self.child_cross_w(node, child, avail_w);
        let rect = Rect {
            x: viewport.x + x_off,
            y: viewport.y - offset,
            w: child_w,
            h: child_h,
        };
        let overflow = child_h > viewport.h;
        let bar = match body.scrollbar {
            Some((track_style, thumb_style)) if overflow && viewport.w > 0 => Some(ScrollBar {
                track: Rect {
                    x: viewport.right() - 1,
                    y: viewport.y,
                    w: 1,
                    h: viewport.h,
                },
                track_style,
                thumb_style,
                arrows: body.arrows,
            }),
            _ => None,
        };
        self.nodes[index].body = Body::Scroll {
            metrics: ScrollMetrics {
                content_height: child_h.max(0) as usize,
                viewport_height: viewport.h.max(0) as usize,
                offset: offset.max(0) as usize,
            },
            viewport,
            bar,
        };
        self.place(child, rect, clip, Some(index))
    }
}

/// Width and height, or left and top: the axes are the indices 0 (across) and 1 (down).
type Pair = [f32; 2];

/// The space a node is measured in along one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Room {
    /// As much as it wants.
    Free,
    /// What it wants, and the limit is known.
    AtMost(f32),
    /// Exactly this.
    Exact(f32),
}

impl Room {
    fn cells(self) -> Option<f32> {
        match self {
            Room::Free => None,
            Room::AtMost(cells) | Room::Exact(cells) => Some(cells),
        }
    }

    fn is_exact(self) -> bool {
        matches!(self, Room::Exact(_))
    }

    /// The room inside an edge of `edge` cells.
    fn within(self, edge: f32) -> Room {
        match self {
            Room::Free => Room::Free,
            Room::AtMost(cells) => Room::AtMost((cells - edge).max(0.0)),
            Room::Exact(cells) => Room::Exact((cells - edge).max(0.0)),
        }
    }

    /// The room under the node's largest size.
    fn limited(self, max: Option<f32>) -> Room {
        match (self, max) {
            (room, None) => room,
            (Room::Free, Some(max)) => Room::AtMost(max),
            (Room::AtMost(cells), Some(max)) => Room::AtMost(cells.min(max)),
            (Room::Exact(cells), Some(max)) => Room::Exact(cells.min(max)),
        }
    }

    /// Whether a text that was `size` cells large in the room `earlier` is so in this one.
    fn is_answered_by(self, earlier: Room, size: f32) -> bool {
        match (self, earlier) {
            (Room::Exact(cells), _) if cells == size => true,
            (Room::AtMost(cells), Room::Free) => size <= cells,
            (Room::AtMost(cells), Room::AtMost(more)) if more > cells => size <= cells,
            _ => self == earlier,
        }
    }

    fn key(self) -> (u8, u32) {
        match self {
            Room::Free => (0, 0),
            Room::AtMost(cells) => (1, cells.to_bits()),
            Room::Exact(cells) => (2, cells.to_bits()),
        }
    }
}

/// A measured node: its size and, when it was placed, its children with their offsets.
#[derive(Default)]
struct Placed {
    size: Pair,
    children: Vec<(Pair, Placed)>,
}

/// Where [`Shares::emit`] puts a node.
struct Spot {
    /// The offset inside the parent, not rounded.
    offset: Pair,
    /// The parent's place on the screen, not rounded.
    origin: Pair,
    /// The parent's cell on the screen.
    parent: [i32; 2],
    clip: Rect,
    /// The parent's index.
    index: Option<usize>,
}

/// The cells of padding and frame of the node along `axis`.
fn edge(node: &Node, axis: usize) -> f32 {
    [extras_w(node), extras_h(node)][axis] as f32
}

/// The cells of padding and frame before the content.
fn lead(node: &Node, axis: usize) -> f32 {
    let padding = [node.padding.left, node.padding.top][axis];
    (i32::from(padding) + frame_thickness(node)) as f32
}

fn smallest(node: &Node, axis: usize) -> f32 {
    f32::from([node.min_width, node.min_height][axis])
}

fn largest(node: &Node, axis: usize) -> Option<f32> {
    let max = [node.max_width, node.max_height][axis];
    (max != u16::MAX).then_some(f32::from(max))
}

/// `size` between the node's smallest and largest size; the largest counts when they contradict.
fn within_limits(node: &Node, axis: usize, size: f32) -> f32 {
    match largest(node, axis) {
        Some(max) if size > max => max,
        _ => size.max(smallest(node, axis)),
    }
}

/// [`within_limits`], but never smaller than padding and frame.
fn bounded(node: &Node, axis: usize, size: f32) -> f32 {
    within_limits(node, axis, size).max(edge(node, axis))
}

/// The size the node names itself, in a parent whose content is `owner` cells large.
fn named(node: &Node, axis: usize, owner: Option<f32>) -> Option<f32> {
    match [node.width, node.height][axis] {
        Size::Fixed(cells) => Some(f32::from(cells)),
        Size::Percent(part) => owner.map(|cells| cells * f32::from(part) / 100.0),
        Size::Flex(_) | Size::Fit => None,
    }
}

/// The node's weight in the free space.
fn grows(node: &Node) -> f32 {
    match (node.width, node.height) {
        (Size::Flex(weight), _) | (_, Size::Flex(weight)) => f32::from(weight),
        _ => 0.0,
    }
}

/// `value` in whole cells: to the nearest one, or up or down as told.
fn to_cells(value: f32, up: bool, down: bool) -> i32 {
    const NEAR: f32 = 0.0001;
    let part = value - value.floor();
    let floor = value.floor() as i32;
    if part < NEAR {
        floor
    } else if part > 1.0 - NEAR || up {
        floor + 1
    } else if down {
        floor
    } else {
        floor + i32::from(part >= 0.5)
    }
}

/// The layout of [`LayoutOptions::exact_shares`].
struct Shares {
    ctx: Ctx,
    /// [`LayoutOptions::flex_none`].
    flex_none: bool,
    sizes: HashMap<(usize, [(u8, u32); 2]), Pair>,
    /// The rooms each text was measured in and its size there. A later question that an earlier
    /// answer fits gets that answer: it shows in the sizes, so it is part of the rules.
    texts: HashMap<usize, Vec<([Room; 2], Pair)>>,
}

impl Shares {
    /// The size of `node` in `room`; its children are placed when `place` is set.
    fn measure(&mut self, node: &Node, room: [Room; 2], place: bool) -> Placed {
        let memo = (key(node), room.map(Room::key));
        if !place && let Some(&size) = self.sizes.get(&memo) {
            return Placed {
                size,
                children: Vec::new(),
            };
        }
        let placed = match &node.kind {
            Kind::Row(children) => self.line_of(node, children, 0, room, place),
            Kind::Column(children) => self.line_of(node, children, 1, room, place),
            Kind::Text(_) | Kind::Table(_) => {
                let earlier = self.texts.get(&key(node)).into_iter().flatten();
                let mut fitting = earlier.filter(|(earlier, size)| {
                    [0, 1]
                        .iter()
                        .all(|&axis| room[axis].is_answered_by(earlier[axis], size[axis]))
                });
                if let Some(&(_, size)) = fitting.next() {
                    return Placed {
                        size,
                        children: Vec::new(),
                    };
                }
                let placed = self.sized(node, room, |shares, inner| match &node.kind {
                    Kind::Text(body) => shares.text_size(node, body, inner),
                    Kind::Table(body) => shares.table_size(node, body, inner),
                    _ => [0.0; 2],
                });
                let earlier = self.texts.entry(key(node)).or_default();
                earlier.push((room, placed.size));
                placed
            }
            Kind::Boxed(body) => self.around(node, std::slice::from_ref(&*body.child), room, place),
            Kind::Stack(children) => self.around(node, children, room, place),
            Kind::Scroll(body) => self.sized(node, room, |shares, inner| {
                shares
                    .measure(&body.child, [inner[0], Room::Free], false)
                    .size
            }),
            Kind::Spacer | Kind::Custom(_) => self.sized(node, room, |_, _| [0.0; 2]),
        };
        self.sizes.insert(memo, placed.size);
        placed
    }

    /// A node without placed children: exactly the room, or the size of its content.
    fn sized(
        &mut self,
        node: &Node,
        room: [Room; 2],
        content: impl FnOnce(&mut Shares, [Room; 2]) -> Pair,
    ) -> Placed {
        let content = match room {
            [Room::Exact(_), Room::Exact(_)] => [0.0; 2],
            _ => content(self, [0, 1].map(|axis| room[axis].within(edge(node, axis)))),
        };
        let size = [0, 1].map(|axis| {
            let size = match room[axis] {
                Room::Exact(cells) => cells,
                _ => content[axis] + edge(node, axis),
            };
            bounded(node, axis, size)
        });
        Placed {
            size,
            children: Vec::new(),
        }
    }

    /// The size of a text: as wide as its widest row, at least one cell. In a width that is only a
    /// limit, the height is a limit too (one row when it is not known).
    fn text_size(&mut self, node: &Node, body: &TextBody, room: [Room; 2]) -> Pair {
        let cols = room[0].cells().map_or(0, |cells| cells.floor() as i32);
        let rows = self
            .ctx
            .text_rows(node, body, if cols > 0 { cols } else { i32::MAX });
        let widest = rows.iter().map(Line::width).max().unwrap_or(0).max(1) as f32;
        let height = rows.len().max(1) as f32;
        match room[0] {
            Room::AtMost(cells) => [
                widest.min(cells),
                height.min(room[1].cells().unwrap_or(1.0)),
            ],
            _ => [widest, height],
        }
    }

    /// The size of a table: as wide as its room where that is known (its columns fill it), and
    /// wider only in a width that is given exactly. Its height is never limited here.
    fn table_size(&mut self, node: &Node, body: &TableBody, room: [Room; 2]) -> Pair {
        let cols = room[0].cells().map(|cells| (cells.floor() as i32).max(1));
        let grid = self.ctx.table_grid(node, body, cols);
        let width = match (room[0], cols) {
            (Room::AtMost(_), Some(cols)) => grid.width().min(cols),
            _ => grid.width(),
        };
        [width as f32, grid.height() as f32]
    }

    /// A node whose children each fill its content (a box, a stack).
    fn around(&mut self, node: &Node, children: &[Node], room: [Room; 2], place: bool) -> Placed {
        let mut placed = self.sized(node, room, |shares, inner| {
            let mut size = [0.0f32; 2];
            for child in children {
                let one = shares.measure(child, inner, false).size;
                size = [size[0].max(one[0]), size[1].max(one[1])];
            }
            size
        });
        if place {
            let offset = [lead(node, 0), lead(node, 1)];
            for child in children {
                // A child that fills the content by its own size keeps the room it got that size
                // in: its children were measured in it.
                let given = [0, 1].map(|axis| room[axis].within(edge(node, axis)));
                let own = self.measure(child, given, false).size;
                let inner = [0, 1].map(|axis| {
                    let full = placed.size[axis] - edge(node, axis);
                    match own[axis] == full {
                        true => given[axis],
                        false => Room::Exact(full.max(0.0)),
                    }
                });
                let child = self.measure(child, inner, true);
                placed.children.push((offset, child));
            }
        }
        placed
    }

    /// The size `child` starts from along `main`, before free space is shared.
    fn basis(
        &mut self,
        node: &Node,
        child: &Node,
        main: usize,
        room: [Room; 2],
        inner: [Option<f32>; 2],
    ) -> f32 {
        if let Some(size) = named(child, main, inner[main]) {
            return size.max(edge(child, main));
        }
        let cross = 1 - main;
        let mut wanted = [0, 1].map(|axis| match named(child, axis, inner[axis]) {
            Some(size) => Room::Exact(size),
            None => inner[axis].map_or(Room::Free, Room::AtMost),
        });
        if let (Room::AtMost(size), Room::Exact(_)) = (wanted[cross], room[cross])
            && align_of(node, child) == Align::Stretch
        {
            wanted[cross] = Room::Exact(size);
        }
        let wanted = [0, 1].map(|axis| wanted[axis].limited(largest(child, axis)));
        self.measure(child, wanted, false).size[main].max(edge(child, main))
    }

    /// The node's weight in giving up space: a node with a fixed size keeps it.
    fn shrinks(&self, node: &Node) -> f32 {
        match (node.width, node.height) {
            _ if matches!(node.kind, Kind::Table(_)) => 0.0,
            (Size::Fixed(_), _) | (_, Size::Fixed(_)) => 0.0,
            (Size::Flex(0), _) | (_, Size::Flex(0)) if self.flex_none => 0.0,
            _ => 1.0,
        }
    }

    /// Shares `free` cells (or what is missing, below 0) between the children along `main`.
    fn share(&self, children: &[Node], main: usize, bases: &[f32], free: f32) -> Vec<f32> {
        let start: Vec<f32> = children
            .iter()
            .zip(bases)
            .map(|(child, &basis)| within_limits(child, main, basis))
            .collect();
        // The weight of each child: of its size when space is missing.
        let weights: Vec<f32> = children
            .iter()
            .zip(&start)
            .map(|(child, &size)| match free < 0.0 {
                true => -self.shrinks(child) * size,
                false => grows(child),
            })
            .collect();
        let mut total: f32 = match free < 0.0 {
            true => (children.iter().zip(bases))
                .map(|(child, &basis)| -self.shrinks(child) * basis)
                .sum(),
            false => weights.iter().sum(),
        };
        let mut left = free;
        // Children that a share would push over a limit stop there; the others share the rest.
        let mut stopped = 0.0;
        let before = total;
        for (index, child) in children.iter().enumerate() {
            if weights[index] == 0.0 || free == 0.0 {
                continue;
            }
            let wanted = start[index] + free / before * weights[index];
            let size = bounded(child, main, wanted);
            if size != wanted {
                stopped += size - start[index];
                total -= match free < 0.0 {
                    true => -self.shrinks(child) * bases[index],
                    false => weights[index],
                };
            }
        }
        left -= stopped;
        children
            .iter()
            .enumerate()
            .map(|(index, child)| {
                let weight = weights[index];
                if weight == 0.0 || (left == 0.0) || (left < 0.0) != (free < 0.0) {
                    return start[index];
                }
                // When every child has stopped, the share is infinite: each goes to its limit.
                let part = match total == 0.0 && free < 0.0 {
                    true => weight,
                    false => left / total * weight,
                };
                bounded(child, main, start[index] + part)
            })
            .collect()
    }

    /// A row (`main` 0) or a column (`main` 1).
    fn line_of(
        &mut self,
        node: &Node,
        children: &[Node],
        main: usize,
        room: [Room; 2],
        place: bool,
    ) -> Placed {
        if children.is_empty() {
            return self.sized(node, room, |_, _| [0.0; 2]);
        }
        let cross = 1 - main;
        let none_left = room
            .iter()
            .any(|room| matches!(room, Room::AtMost(cells) if *cells <= 0.0));
        if !place && (none_left || room.iter().all(|room| room.is_exact())) {
            let size =
                [0, 1].map(|axis| bounded(node, axis, room[axis].cells().unwrap_or(0.0).max(0.0)));
            return Placed {
                size,
                children: Vec::new(),
            };
        }
        let inner = [0, 1].map(|axis| {
            let edge = edge(node, axis);
            room[axis].cells().map(|cells| {
                let most = largest(node, axis).map_or(f32::MAX, |max| max - edge);
                (cells - edge)
                    .min(most)
                    .max((smallest(node, axis) - edge).max(0.0))
            })
        });
        let gaps = f32::from(node.gap) * (children.len() - 1) as f32;

        // Where each child starts: a child that is the only one that can change takes what is left.
        let mut flexible = children
            .iter()
            .filter(|child| grows(child) != 0.0 || self.shrinks(child) != 0.0);
        let only = match (room[main], flexible.next(), flexible.next()) {
            (Room::Exact(_), Some(child), None) if grows(child) * self.shrinks(child) != 0.0 => {
                Some(key(child))
            }
            _ => None,
        };
        let bases: Vec<f32> = children
            .iter()
            .map(|child| match only == Some(key(child)) {
                true => 0.0,
                false => self.basis(node, child, main, room, inner),
            })
            .collect();
        let used: f32 = gaps
            + children
                .iter()
                .zip(&bases)
                .map(|(child, &basis)| within_limits(child, main, basis))
                .sum::<f32>();

        let mut space = inner[main];
        let mut by_content = false;
        let least = smallest(node, main) - edge(node, main);
        if !room[main].is_exact() {
            let most = largest(node, main).map(|max| max - edge(node, main));
            if smallest(node, main) > 0.0 && used < least {
                space = Some(least);
            } else if most.is_some_and(|most| used > most) {
                space = most;
            } else {
                by_content = true;
                if children.iter().all(|child| grows(child) == 0.0) || grows(node) == 0.0 {
                    space = Some(used);
                }
            }
        }
        let free = match space {
            Some(space) if !by_content => space - used,
            _ => 0.0,
        };
        let sizes = self.share(children, main, &bases, free);
        let mut left = free - (sizes.iter().sum::<f32>() + gaps - used);

        // The other axis.
        let rooms: Vec<[Room; 2]> = children
            .iter()
            .zip(&sizes)
            .map(|(child, &size)| {
                let across = match (named(child, cross, inner[cross]), inner[cross]) {
                    (Some(size), _) => Room::Exact(size),
                    (None, None) => Room::Free,
                    (None, Some(cells)) => {
                        let stretched = align_of(node, child) == Align::Stretch;
                        match room[cross].is_exact() && stretched {
                            true => Room::Exact(cells),
                            false => Room::AtMost(cells),
                        }
                    }
                };
                let mut both = [Room::Exact(size); 2];
                both[cross] = across;
                [0, 1].map(|axis| both[axis].limited(largest(child, axis)))
            })
            .collect();
        let mut tallest = 0.0f32;
        let mut across: Vec<f32> = Vec::with_capacity(children.len());
        // A child that is not stretched is placed right away: a box in a room of nothing is
        // measured as nothing, but placed in its real size.
        let mut done: Vec<Option<Placed>> = Vec::with_capacity(children.len());
        for (child, &room) in children.iter().zip(&rooms) {
            let stretched = align_of(node, child) == Align::Stretch
                && named(child, cross, inner[cross]).is_none();
            let one = self.measure(child, room, place && !stretched);
            let size = one.size[cross];
            tallest = tallest.max(size);
            across.push(size);
            done.push((place && !stretched).then_some(one));
        }
        let around = edge(node, cross);
        let depth = match (room[cross], inner[cross]) {
            (Room::Exact(_), Some(cells)) => cells,
            _ => bounded(node, cross, tallest + around) - around,
        };

        // Along the main axis.
        if matches!(room[main], Room::AtMost(_)) && left > 0.0 {
            left = match smallest(node, main) > 0.0 {
                true => (least - (space.unwrap_or(0.0) - left)).max(0.0),
                false => 0.0,
            };
        }
        let (before, between) = match node.justify {
            Justify::Start => (0.0, 0.0),
            Justify::Center => (left / 2.0, 0.0),
            Justify::End => (left, 0.0),
            Justify::SpaceBetween if children.len() > 1 => {
                (0.0, left.max(0.0) / (children.len() - 1) as f32)
            }
            Justify::SpaceBetween => (0.0, 0.0),
        };
        let mut placed = Placed::default();
        let mut at = lead(node, main) + before;
        let steps = between + f32::from(node.gap);
        for (index, child) in children.iter().enumerate() {
            if place {
                let one = match done[index].take() {
                    Some(one) => one,
                    None => {
                        let mut room = rooms[index];
                        room[cross] = Room::Exact(depth).limited(largest(child, cross));
                        self.measure(child, room, true)
                    }
                };
                let shift = match align_of(node, child) {
                    Align::Start | Align::Stretch => 0.0,
                    Align::Center => (depth - across[index]) / 2.0,
                    Align::End => depth - across[index],
                };
                let mut offset = [at; 2];
                offset[cross] = lead(node, cross) + shift;
                placed.children.push((offset, one));
            }
            at += sizes[index]
                + if index + 1 < children.len() {
                    steps
                } else {
                    0.0
                };
        }
        at += edge(node, main) - lead(node, main);
        let mut size = [at; 2];
        size[cross] = depth + around;
        placed.size = [0, 1].map(|axis| {
            let size = match room[axis] {
                Room::Exact(cells) => cells,
                _ => size[axis],
            };
            bounded(node, axis, size)
        });
        placed
    }

    /// Records a placed node and its children in whole cells.
    fn emit(&mut self, node: &Node, placed: &Placed, spot: Spot) -> usize {
        // Every kind that measures its own content is a text to the rounding.
        let is_text = matches!(node.kind, Kind::Text(_) | Kind::Table(_));
        let mut from = [0i32; 2];
        let mut size = [0i32; 2];
        let mut origin = [0.0f32; 2];
        for axis in [0, 1] {
            from[axis] = spot.parent[axis] + to_cells(spot.offset[axis], false, is_text);
            origin[axis] = spot.origin[axis] + spot.offset[axis];
            let whole = placed.size[axis];
            let broken = (whole - whole.round()).abs() > 0.0001;
            let end = to_cells(origin[axis] + whole, is_text && broken, is_text && !broken);
            size[axis] = (end - to_cells(origin[axis], false, is_text)).max(1);
        }
        let rect = Rect {
            x: from[0],
            y: from[1],
            w: size[0],
            h: size[1],
        };
        let frame = frame_thickness(node) as u16;
        let content = rect.inset(Edges::all(frame)).inset(node.padding);
        let index = self.ctx.nodes.len();
        self.ctx.nodes.push(LNode {
            rect,
            clip: spot.clip,
            content,
            id: node.id,
            parent: spot.index,
            children: Vec::new(),
            fill: node.fill,
            body: Body::Plain,
        });
        let list: &[Node] = match &node.kind {
            Kind::Row(list) | Kind::Column(list) | Kind::Stack(list) => list,
            Kind::Boxed(body) => {
                self.ctx.nodes[index].body = Body::Frame {
                    border: body.border,
                    style: body.border_style,
                    title: body.title.clone(),
                };
                std::slice::from_ref(&*body.child)
            }
            Kind::Text(body) => {
                let rows = self.ctx.text_rows(node, body, content.w);
                let align = body.align;
                self.ctx.nodes[index].body = Body::Text { rows, align };
                &[]
            }
            Kind::Table(body) => {
                let grid = self.ctx.table_grid(node, body, Some(content.w));
                self.ctx.nodes[index].body = Body::Table(grid);
                &[]
            }
            Kind::Scroll(body) => {
                let clip = spot.clip.intersect(&content);
                let child = self.emit_scrolled(body, content, clip, index);
                self.ctx.nodes[index].children = vec![child];
                &[]
            }
            Kind::Custom(painter) => {
                self.ctx.nodes[index].body = Body::Custom(painter.clone());
                &[]
            }
            Kind::Spacer => &[],
        };
        for (child, (offset, one)) in list.iter().zip(&placed.children) {
            let spot = Spot {
                offset: *offset,
                origin,
                parent: from,
                clip: spot.clip,
                index: Some(index),
            };
            let child = self.emit(child, one, spot);
            self.ctx.nodes[index].children.push(child);
        }
        index
    }

    /// The content of a scroll node: as high as it wants to be, but at least the viewport.
    fn emit_scrolled(
        &mut self,
        body: &crate::node::ScrollBody,
        viewport: Rect,
        clip: Rect,
        index: usize,
    ) -> usize {
        let child = &*body.child;
        let height = |shares: &mut Shares, cols: f32| {
            let room = [Room::Exact(cols), Room::Free];
            to_cells(shares.measure(child, room, false).size[1], true, false)
        };
        let whole = viewport.w as f32;
        let mut cols = whole;
        let mut rows = height(self, cols);
        let mut bar = None;
        if let Some((track_style, thumb_style)) = body.scrollbar
            && rows > viewport.h
            && viewport.w > 1
        {
            // Content and bar are two children of a row. The content wants the whole width, so both
            // give up space in proportion, and the content keeps a fraction of the bar's column.
            cols = whole * whole / (whole + 1.0);
            rows = height(self, cols);
            bar = Some(ScrollBar {
                track: Rect {
                    x: viewport.right() - 1,
                    y: viewport.y,
                    w: 1,
                    h: viewport.h,
                },
                track_style,
                thumb_style,
                arrows: body.arrows,
            });
        }
        let rows = rows.max(viewport.h);
        let furthest = rows - viewport.h;
        let offset = match body.follow_tail {
            true => furthest,
            false => i32::try_from(body.offset).map_or(furthest, |offset| offset.min(furthest)),
        };
        self.ctx.nodes[index].body = Body::Scroll {
            metrics: ScrollMetrics {
                content_height: rows.max(0) as usize,
                viewport_height: viewport.h.max(0) as usize,
                offset: offset.max(0) as usize,
            },
            viewport,
            bar,
        };
        let mut beside = viewport;
        beside.w -= i32::from(bar.is_some());
        let clip = clip.intersect(&beside);
        let room = [Room::Exact(cols), Room::Exact(rows as f32)];
        let placed = self.measure(child, room, true);
        let spot = Spot {
            offset: [0.0; 2],
            origin: [viewport.x as f32, (viewport.y - offset) as f32],
            parent: [viewport.x, viewport.y - offset],
            clip,
            index: Some(index),
        };
        self.emit(child, &placed, spot)
    }
}

/// Offset of the first child and extra space after each child, for the leftover of a main axis.
fn justify_offsets(
    justify: Justify,
    avail: i32,
    gap: i32,
    sizes: &[i32],
    has_flex: bool,
) -> (i32, Vec<i32>) {
    let count = sizes.len() as i32;
    let used: i32 = sizes.iter().sum::<i32>() + gap * (count - 1).max(0);
    let leftover = avail - used;
    if has_flex || leftover <= 0 || count == 0 {
        return (0, Vec::new());
    }
    match justify {
        Justify::Start => (0, Vec::new()),
        Justify::Center => (leftover / 2, Vec::new()),
        Justify::End => (leftover, Vec::new()),
        Justify::SpaceBetween if count > 1 => {
            let slots = count - 1;
            let each = leftover / slots;
            let extra = leftover % slots;
            (0, (0..slots).map(|i| each + i32::from(i < extra)).collect())
        }
        Justify::SpaceBetween => (0, Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::Border;

    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn id(n: u64) -> NodeId {
        NodeId(n)
    }

    fn rect(tree: &LayoutTree, n: u64) -> Rect {
        tree.rect_of(id(n)).unwrap_or_default()
    }

    fn text(s: &str) -> Node {
        Node::label(s, Style::new())
    }

    fn area(w: i32, h: i32) -> Rect {
        r(0, 0, w, h)
    }

    const BOX_RECORD: &str = include_str!("../../../lanes/t18/box_layout_probe.out");

    /// The options of the recorded boxes.
    const RECORDED: LayoutOptions = LayoutOptions {
        break_after_marks: true,
        exact_shares: true,
        clear_blanks: true,
        bar_arrows: true,
        whole_titles: true,
        flex_none: true,
        middle_cut: true,
        fixed_tabs: 2,
    };

    /// A tab is two columns wide wherever it stands, also in the width a text asks for; without the
    /// option it reaches to the next stop. The recorded widths are compared in `wrap.rs`.
    #[test]
    fn a_tab_has_a_fixed_width_only_with_the_option() {
        let shown = |options| {
            let root = Node::row(vec![text("a\tb\tc").id(id(1))]);
            let tree = layout_with(&root, area(20, 1), options);
            let node = tree.nodes.iter().find(|node| node.id == Some(id(1)));
            let node = node.unwrap();
            let Body::Text { rows, .. } = &node.body else {
                panic!("a text");
            };
            (rows[0].text(), node.rect.w)
        };
        assert_eq!(shown(RECORDED), ("a  b  c".to_string(), 7));
        let stops = LayoutOptions {
            fixed_tabs: 0,
            ..RECORDED
        };
        assert_eq!(shown(stops), ("a   b   c".to_string(), 9));
        assert_eq!(LayoutOptions::default().fixed_tabs, 0);
    }

    /// The rows of lanes/t18/truncate_probe.out: eleven texts in boxes of 1 to 18 columns, three
    /// of them with characters of two columns. The rows are compared before they are painted: a
    /// row that is wider than its box runs over its edge in the original.
    #[test]
    fn a_text_too_wide_is_cut_in_the_middle_as_recorded() {
        let (mut rows, mut other, mut elsewhere) = (0, Vec::new(), 0);
        for line in include_str!("../../../lanes/t18/truncate_probe.out").lines() {
            // The only escapes of the record: two characters of two columns.
            let line = line.replace("\\u4e16", "\u{4e16}");
            let line = line.replace("\\u754c", "\u{754c}");
            let fields: Vec<&str> = line.split('\t').collect();
            let [width, content, recorded] = fields[..] else {
                panic!("{line}");
            };
            let node = text(content).wrap(WrapMode::NoWrap).ellipsis(true);
            let root = Node::column(vec![node.id(id(1)).w(width.parse().unwrap()).h(1)]);
            let row = |options| {
                let tree = layout_with(&root, area(20, 2), options);
                let node = tree.nodes.iter().find(|node| node.id == Some(id(1)));
                let Body::Text { rows, .. } = &node.unwrap().body else {
                    panic!("a text");
                };
                rows.first().map(Line::text).unwrap_or_default()
            };
            rows += 1;
            if row(RECORDED).trim_end() != recorded {
                other.push(format!("{line}: {:?}", row(RECORDED)));
            }
            let at_the_end = LayoutOptions {
                middle_cut: false,
                ..RECORDED
            };
            elsewhere += usize::from(row(at_the_end) != recorded);
        }
        assert_eq!((rows, other.len()), (198, 0), "{}", other.join("\n"));
        assert!(elsewhere > 0, "no recorded row shows the rule");
    }

    /// The dots of a cut row have the style of the text before them, or their own; the end of a row is
    /// cut without it. (The recorded colours are those of lanes/t18/diff_frames_probe.out, compared in
    /// zc-tui.)
    #[test]
    fn dots_have_their_own_style_only_when_it_is_given() {
        let (first, second, dots) = (Style::new().bold(), Style::new().italic(), Style::new());
        let content = vec![Span::new("abcd", first), Span::new("efgh", second)];
        let plain = Node::text(content).wrap(WrapMode::NoWrap).ellipsis(true);
        let styles = |node: &Node, options| {
            let tree = layout_with(node, area(7, 1), options);
            let Body::Text { rows, .. } = &tree.nodes[0].body else {
                panic!("a text");
            };
            let spans = rows[0].spans.iter();
            spans
                .map(|span| (span.text.to_string(), span.style))
                .collect::<Vec<_>>()
        };
        let row = |dots| {
            let parts = [("ab", first), ("...", dots), ("gh", second)];
            parts
                .map(|(text, style)| (text.to_string(), style))
                .to_vec()
        };
        assert_eq!(styles(&plain, RECORDED), row(first));
        let styled = plain.clone().dots(dots);
        assert_eq!(styles(&styled, RECORDED), row(dots));
        let at_the_end = LayoutOptions::default();
        assert_eq!(styles(&styled, at_the_end), styles(&plain, at_the_end));
    }

    /// The frames of lanes/t18/box_title_probe.out: seven titles in frames of 15 widths and 3
    /// heights, every row. Frames one cell wide or high are not compared: the original draws
    /// their corners, here they have no frame.
    #[test]
    fn whole_titles_are_written_or_left_out_as_recorded() {
        let (mut frames, mut cut) = (0, 0);
        for line in include_str!("../../../lanes/t18/box_title_probe.out").lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let [w, h, title, rows] = fields[..] else {
                panic!("{line}");
            };
            let (w, h): (u16, u16) = (w.parse().unwrap(), h.parse().unwrap());
            if w < 2 || h < 2 {
                continue;
            }
            // The only escapes of the record: the frame's glyphs and two characters of a title.
            let plain = |text: &str| {
                [
                    "250c", "2510", "2514", "2518", "2500", "2502", "4e16", "754c",
                ]
                .iter()
                .fold(text.to_string(), |text, code| {
                    let glyph = char::from_u32(u32::from_str_radix(code, 16).unwrap()).unwrap();
                    text.replace(&format!("\\u{code}"), &glyph.to_string())
                })
            };
            let root = Node::boxed(Border::Single, Node::spacer())
                .title(vec![crate::wrap::Span::plain(plain(title))]);
            let painted = |options| {
                let mut grid = crate::grid::Grid::new(w, h);
                let laid_out = layout_with(&root, Rect::from_size(w, h), options);
                crate::paint::paint(&laid_out, &mut grid);
                grid.text_lines().join(";")
            };
            frames += 1;
            assert_eq!(painted(RECORDED), plain(rows), "{line}");
            let titles_cut = LayoutOptions {
                whole_titles: false,
                ..RECORDED
            };
            cut += usize::from(painted(titles_cut) != plain(rows));
        }
        assert_eq!(frames, 196);
        assert!(cut > 0, "no recorded frame shows the rule");
    }

    /// The node `words` spell (the notation is described in the probe), and the ids of the nodes
    /// of the original: a box with a frame is two nodes here, a frame and what is in it.
    fn recorded_node(words: &mut dyn Iterator<Item = &str>, next_id: &mut u64) -> Node {
        let kind = words.next().unwrap();
        recorded_part(kind, words, next_id).0
    }

    fn recorded_part<'a>(
        kind: &'a str,
        words: &mut dyn Iterator<Item = &'a str>,
        next_id: &mut u64,
    ) -> (Node, Option<&'a str>) {
        let own = id(*next_id);
        *next_id += 1;
        let content = id(*next_id);
        *next_id += u64::from(kind == "scroll");
        let mut node = match kind {
            "text" => text(""),
            "row" => Node::row(Vec::new()),
            _ => Node::column(Vec::new()),
        };
        let align = |name: &str| match name {
            "center" => Align::Center,
            "flex-end" => Align::End,
            "flex-start" => Align::Start,
            _ => Align::Stretch,
        };
        let (mut grow, mut wide, mut high, mut framed) = (None, None, None, false);
        let mut limits = [0, u16::MAX, 0, u16::MAX];
        let (mut own_align, mut pad) = (None, Edges::NONE);
        let (mut content_pad, mut below) = (0, 0);
        let mut after = words.next();
        while let Some((name, value)) = after.and_then(|word| word.split_once('=')) {
            let cells = value.parse::<u16>().unwrap_or(0);
            match name {
                "t" => node = text(&value.replace('_', " ")),
                "w" => wide = Some(cells),
                "h" => high = Some(cells),
                "grow" => grow = Some(cells),
                "shrink" => grow = Some(0),
                "minW" => limits[0] = cells,
                "maxW" => limits[1] = cells,
                "minH" => limits[2] = cells,
                "maxH" => limits[3] = cells,
                "self" => own_align = Some(align(value)),
                "pad" => pad = Edges::all(cells),
                "px" => pad = Edges::xy(cells, 0),
                "cpad" => content_pad = cells,
                "mb" => below = cells,
                "border" => framed = true,
                "gap" => node = node.gap(cells),
                "align" => node = node.align(align(value)),
                "justify" => {
                    node = node.justify(match value {
                        "center" => Justify::Center,
                        "flex-end" => Justify::End,
                        _ => Justify::SpaceBetween,
                    });
                }
                other => panic!("{other}"),
            }
            after = words.next();
        }
        if after == Some("{") {
            let mut children = Vec::new();
            let mut word = words.next();
            while word != Some("}") {
                let (child, next) = recorded_part(word.unwrap(), words, next_id);
                children.push(child);
                word = next;
            }
            match &mut node.kind {
                Kind::Row(list) | Kind::Column(list) => *list = children,
                _ => panic!("a text has no children"),
            }
            after = words.next();
        }
        if kind == "scroll" {
            let state = crate::widgets::scroll::ScrollState::following();
            node = Node::scroll(&state, node.pad(content_pad).id(content));
            node = node.scrollbar(Style::new(), Style::new());
        }
        if framed {
            node = Node::boxed(Border::Single, node);
        }
        node = node.padding(pad);
        if let Some(weight) = grow {
            node = node.flex(weight);
        }
        if let Some(cells) = wide {
            node = node.w(cells);
        }
        if let Some(cells) = high {
            node = node.h(cells);
        }
        if let Some(align) = own_align {
            node = node.align_self(align);
        }
        node = node.min_width(limits[0]).max_width(limits[1]);
        node = node.min_height(limits[2]).max_height(limits[3]);
        node = node.id(own);
        if below > 0 {
            let mut edges = Edges::NONE;
            edges.bottom = below;
            node = Node::column(vec![node]).padding(edges);
            node = node.min_height(limits[2] + below);
            if let Some(weight) = grow {
                node = node.flex(weight);
            }
        }
        (node, after)
    }

    /// Scroll boxes that stick to their end: every rectangle, the viewport, the bar, and every row
    /// painted, there and after scrolling to the top. Not equal, by exact numbers:
    ///
    /// * 5 lines, three trees whose content is too high only beside the bar: the original goes on
    ///   showing the bar or not, whichever it did in the paint before.
    /// * 88 lines in the length or place of the thumb alone: the original computes it from the
    ///   sizes at the moment the viewport last changed its height, so it depends on what was shown
    ///   before. Here it is what a viewport gets that changes after its content.
    #[test]
    fn scroll_boxes_are_laid_out_and_painted_as_recorded() {
        let record = include_str!("../../../lanes/t18/scroll_box_probe.out");
        let (mut screens, mut thumbs, mut unequal) = (0, 0, Vec::new());
        for line in record.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let (w, h) = fields[1].split_once(' ').unwrap();
            let (w, h): (u16, u16) = (w.parse().unwrap(), h.parse().unwrap());
            let mut count = 0;
            let mut root = recorded_node(&mut fields[2].split(' '), &mut count);
            if fields[0] == "up" {
                to_the_top(&mut root);
            }
            let tree = layout_with(&root, Rect::from_size(w, h), RECORDED);
            let cells = |r: Rect| format!("{} {} {} {}", r.x, r.y, r.w, r.h);
            let shown = tree.nodes().iter().find_map(|node| match &node.body {
                Body::Scroll { viewport, bar, .. } => Some((*viewport, *bar)),
                _ => None,
            });
            let (viewport, bar) = shown.unwrap();
            let bar_cells = bar.map_or("-".to_string(), |bar| cells(bar.track));
            let mut grid = crate::grid::Grid::new(w, h);
            crate::paint::paint(&tree, &mut grid);
            let ascii = |row: &String| -> String {
                let escaped = |c: char| match c.is_ascii() {
                    true => c.to_string(),
                    false => format!("\\u{:04x}", c as u32),
                };
                row.trim_end().chars().map(escaped).collect()
            };
            let rows: Vec<String> = grid.text_lines().iter().map(ascii).collect();
            let mut found = vec![bar_cells, rows.join(";")];
            if fields[0] == "scroll" {
                let rects: Vec<String> = (0..count).map(|n| cells(rect(&tree, n))).collect();
                let mut seen = viewport;
                seen.w -= i32::from(bar.is_some());
                found.splice(0..0, [rects.join(";"), cells(seen)]);
            }
            screens += 1;
            // the thumb is compared by itself
            let without = |field: &str| {
                let mut field = field.to_string();
                for half in ["\\u2588", "\\u2580", "\\u2584"] {
                    field = field.replace(half, "");
                }
                let rows: Vec<&str> = field.split(';').map(str::trim_end).collect();
                rows.join(";")
            };
            if found
                .iter()
                .map(|one| without(one))
                .ne(fields[3..].iter().map(|one| without(one)))
            {
                let recorded = fields[3..].join("\n  ");
                unequal.push(format!("{line}\n  {}\n  {recorded}", found.join("\n  ")));
            } else {
                thumbs += usize::from(found != fields[3..]);
            }
        }
        unequal.sort_by_key(String::len);
        let count = unequal.len();
        unequal.truncate(5);
        let expected = (252, 5, 88);
        assert_eq!((screens, count, thumbs), expected, "{}", unequal.join("\n"));
    }

    /// The rows of lanes/t18/table_grid_probe.out: 15 tables at 34 widths with a text under them, the
    /// table's rectangle, the row of that text and every row painted. Not equal: lines 375 to 380,
    /// the table with characters of two columns on screens of 1 to 6 columns. In a column of one
    /// cell the original gives such a character two rows and paints it over the line beside it;
    /// that is not taken over.
    #[test]
    fn tables_are_laid_out_and_painted_as_recorded() {
        let record = include_str!("../../../lanes/t18/table_grid_probe.out");
        let glyph = |escape: &str| {
            let (code, rest) = escape.split_at(4);
            let code = u32::from_str_radix(code, 16).unwrap();
            format!("{}{rest}", char::from_u32(code).unwrap())
        };
        let (mut lines, mut unequal, mut shown) = (0, Vec::new(), Vec::new());
        for (at, line) in record.lines().enumerate() {
            let mut parts = line.split("\\u");
            let first = parts.next().unwrap().to_string();
            let line = parts.fold(first, |all, part| all + &glyph(part));
            let fields: Vec<&str> = line.split('\t').collect();
            let ["grid", width, table, place, under, rows] = fields[..] else {
                panic!("line {}: {} fields", at + 1, fields.len());
            };
            let cell = |cell: &str| Line::plain(cell, Style::new());
            let cells = table.split(';').map(|row| row.split('|').map(cell));
            let cells = cells.map(Iterator::collect).collect();
            let table = Node::table(cells, Style::new()).id(id(1));
            let root = Node::column(vec![table, text("E").id(id(2))]);
            let width: u16 = width.parse().unwrap();
            let tree = layout_with(&root, Rect::from_size(width, 60), RECORDED);
            let mut grid = crate::grid::Grid::new(width, 60);
            crate::paint::paint(&tree, &mut grid);
            let painted = grid.text_lines();
            let painted: Vec<&str> = painted.iter().map(|row| row.trim_end()).collect();
            let painted = painted.join(";");
            let r = rect(&tree, 1);
            let found = [
                format!("{} {} {} {}", r.x, r.y, r.w, r.h),
                rect(&tree, 2).y.to_string(),
                painted.trim_end_matches(';').to_string(),
            ];
            lines += 1;
            if found != [place, under, rows] {
                unequal.push(at + 1);
                let [place_here, under_here, _] = &found;
                shown.push(format!(
                    "line {}: {place_here}, {under_here}; recorded {place}, {under}",
                    at + 1
                ));
            }
        }
        shown.truncate(5);
        let expected = (510, (375..=380).collect::<Vec<usize>>());
        assert_eq!((lines, unequal), expected, "{}", shown.join("\n"));
    }

    /// The other layout measures and places a table by the same rules; there it can be cut.
    #[test]
    fn a_table_has_the_height_of_its_width_in_the_default_layout() {
        let cell = |text: &str| Line::plain(text, Style::new());
        let rows = vec![vec![cell("a"), cell("b")], vec![cell("one two"), cell("c")]];
        let shown = |w: u16| {
            let table = Node::table(rows.clone(), Style::new()).id(id(1));
            let root = Node::column(vec![table, text("E")]);
            let tree = layout(&root, Rect::from_size(w, 9));
            let mut grid = crate::grid::Grid::new(w, 9);
            crate::paint::paint(&tree, &mut grid);
            (rect(&tree, 1), grid.text_lines().join("\n"))
        };
        let (wide, painted) = shown(13);
        assert_eq!(wide, r(0, 0, 13, 5));
        let expected = [
            "\u{250c}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{252c}\u{2500}\u{2500}\u{2510}",
            "\u{2502}a       \u{2502}b \u{2502}",
        ];
        assert_eq!(painted.lines().take(2).collect::<Vec<_>>(), expected);
        let (narrow, painted) = shown(7);
        assert_eq!(narrow, r(0, 0, 7, 6));
        assert_eq!(painted.lines().nth(6).map(str::trim_end), Some("E"));
    }

    /// The rows of lanes/t18/bare_bar_probe.out: scroll boxes of a fixed height whose bar has no
    /// arrows, scrolled to several places. Every row is equal, the thumb with it: the probe gave
    /// the original's slider its viewport once more after the content had its height.
    #[test]
    fn a_bar_without_arrows_is_painted_as_recorded() {
        let (mut screens, mut bars, mut other) = (0, 0, Vec::new());
        for line in include_str!("../../../lanes/t18/bare_bar_probe.out").lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let [high, count, offset, recorded] = fields[..] else {
                panic!("{line}");
            };
            let high: u16 = high.parse().unwrap();
            let list = (0..count.parse().unwrap()).map(|n: usize| text(&format!("l{n}")).h(1));
            let state = crate::widgets::scroll::ScrollState::new();
            let mut scrolled = Node::scroll(&state, Node::column(list.collect()));
            if let Kind::Scroll(body) = &mut scrolled.kind {
                body.offset = offset.parse().unwrap();
            }
            let scrolled = scrolled.scrollbar(Style::new(), Style::new());
            let scrolled = scrolled.w(8).h(high);
            let painted = |node: Node| {
                let mut grid = crate::grid::Grid::new(8, high + 1);
                let root = Node::column(vec![node]);
                let tree = layout_with(&root, Rect::from_size(8, high + 1), RECORDED);
                crate::paint::paint(&tree, &mut grid);
                let rows = grid.text_lines();
                let rows: Vec<&str> = rows.iter().map(|row| row.trim_end()).collect();
                rows.join(";")
            };
            let recorded =
                ["2588", "2580", "2584"]
                    .iter()
                    .fold(recorded.to_string(), |rows, code| {
                        let glyph = char::from_u32(u32::from_str_radix(code, 16).unwrap()).unwrap();
                        rows.replace(&format!("\\u{code}"), &glyph.to_string())
                    });
            screens += 1;
            bars += usize::from(!recorded.is_ascii());
            assert!(recorded.is_ascii() || painted(scrolled.clone()) != recorded);
            let found = painted(scrolled.bar_without_arrows());
            if found != recorded {
                other.push(format!("{line}\n  {found}"));
            }
        }
        let count = other.len();
        other.truncate(5);
        let expected = (159, 151, 0);
        assert_eq!((screens, bars, count), expected, "{}", other.join("\n"));
    }

    fn to_the_top(node: &mut Node) {
        match &mut node.kind {
            Kind::Scroll(body) => body.follow_tail = false,
            Kind::Row(list) | Kind::Column(list) => list.iter_mut().for_each(to_the_top),
            _ => {}
        }
    }

    /// Every rectangle of every recorded tree: 25 plain ones and 400 of a fixed random sequence.
    /// Five of these differ, on screens of 6, 7 and 10 columns with children wider than the
    /// screen; the rule behind them is not found.
    #[test]
    fn exact_shares_put_every_node_where_it_was_recorded() {
        let (trees, unequal) = misplaced(BOX_RECORD, RECORDED);
        let count = unequal.len();
        let shown = &unequal[..count.min(12)];
        assert_eq!((trees, count), (425, 5), "{}", shown.join("\n"));
    }

    /// Every rectangle of the 218 trees of lanes/t18/flex_none_probe.out, 208 of them with a node
    /// that has no size and gives up nothing. Without `flex_none` it gives up its share. Four of
    /// these differ, on screens far too low: a padded box pressed down to its padding keeps its
    /// size in the original, or pushes on what follows. The same happens there without any node of
    /// weight 0; the rule behind it is not found.
    #[test]
    fn a_node_of_weight_nothing_keeps_its_size_as_recorded() {
        let record = include_str!("../../../lanes/t18/flex_none_probe.out");
        let (trees, unequal) = misplaced(record, RECORDED);
        let count = unequal.len();
        let shown = &unequal[..count.min(12)];
        assert_eq!((trees, count), (218, 4), "{}", shown.join("\n"));
        let given_up = LayoutOptions {
            flex_none: false,
            ..RECORDED
        };
        assert!(misplaced(record, given_up).1.len() > count);
    }

    /// The number of trees in `record` (lines of the kind `layout`) and those with a rectangle
    /// that is not the recorded one, the shortest first.
    fn misplaced(record: &str, options: LayoutOptions) -> (usize, Vec<String>) {
        let (mut trees, mut unequal) = (0, Vec::new());
        for line in record.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let ["layout", size, tree, rects] = fields[..] else {
                continue;
            };
            let numbers = |list: &str| -> Vec<i32> {
                list.split(' ').map(|word| word.parse().unwrap()).collect()
            };
            let size = numbers(size);
            let mut count = 0;
            let root = recorded_node(&mut tree.split(' '), &mut count);
            let found = layout_with(&root, area(size[0], size[1]), options);
            let found: Vec<String> = (0..count)
                .map(|n| rect(&found, n))
                .map(|r| format!("{} {} {} {}", r.x, r.y, r.w, r.h))
                .collect();
            trees += 1;
            if found.join(";") != rects {
                let found = found.join(";");
                unequal.push(format!(
                    "{}x{} {tree}\n  {found}\n  {rects}",
                    size[0], size[1]
                ));
            }
        }
        unequal.sort_by_key(String::len);
        (trees, unequal)
    }

    /// Trees whose parts run over each other, every row as painted. Without `clear_blanks` the
    /// blanks are written.
    #[test]
    fn clear_blanks_leave_what_is_under_them_as_recorded() {
        let (mut trees, mut written) = (0, 0);
        for line in BOX_RECORD.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let ["paint", size, tree, rows] = fields[..] else {
                continue;
            };
            let (w, h) = size.split_once(' ').unwrap();
            let (w, h): (u16, u16) = (w.parse().unwrap(), h.parse().unwrap());
            let root = recorded_node(&mut tree.split(' '), &mut 0);
            let painted = |options| {
                let mut grid = crate::grid::Grid::new(w, h);
                let laid_out = layout_with(&root, Rect::from_size(w, h), options);
                crate::paint::paint(&laid_out, &mut grid);
                let lines = grid.text_lines();
                let lines: Vec<&str> = lines.iter().map(|line| line.trim_end()).collect();
                lines.join(";")
            };
            trees += 1;
            assert_eq!(painted(RECORDED), rows, "{w}x{h} {tree}");
            let blanks_written = LayoutOptions {
                clear_blanks: false,
                ..RECORDED
            };
            written += usize::from(painted(blanks_written) != rows);
        }
        assert_eq!(trees, 26);
        assert!(written > 0, "no recorded tree shows the rule");
    }

    #[test]
    fn row_of_fixed_children_packs_left_to_right() {
        let root = Node::row(vec![
            Node::spacer().w(10).id(id(1)),
            Node::spacer().w(5).id(id(2)),
            Node::spacer().w(7).id(id(3)),
        ]);
        let tree = layout(&root, area(40, 6));
        assert_eq!(rect(&tree, 1), r(0, 0, 10, 6));
        assert_eq!(rect(&tree, 2), r(10, 0, 5, 6));
        assert_eq!(rect(&tree, 3), r(15, 0, 7, 6));
    }

    #[test]
    fn flex_children_share_the_leftover_by_weight() {
        let root = Node::row(vec![
            Node::spacer().w(10).id(id(1)),
            Node::spacer().width(Size::Flex(1)).id(id(2)),
            Node::spacer().width(Size::Flex(3)).id(id(3)),
        ]);
        let tree = layout(&root, area(50, 4));
        assert_eq!(rect(&tree, 1).w, 10);
        assert_eq!(rect(&tree, 2), r(10, 0, 10, 4));
        assert_eq!(rect(&tree, 3), r(20, 0, 30, 4));
    }

    #[test]
    fn flex_rounding_adds_up_exactly() {
        let root = Node::row(vec![
            Node::spacer().id(id(1)),
            Node::spacer().id(id(2)),
            Node::spacer().id(id(3)),
        ]);
        let tree = layout(&root, area(10, 1));
        let widths: Vec<i32> = (1..=3).map(|n| rect(&tree, n).w).collect();
        assert_eq!(widths.iter().sum::<i32>(), 10);
        assert_eq!(widths, vec![4, 3, 3]);
        assert_eq!(rect(&tree, 3).right(), 10);
    }

    #[test]
    fn percent_is_of_the_content_box_and_gap_is_between_children() {
        let root = Node::row(vec![
            Node::spacer().width(Size::Percent(25)).id(id(1)),
            Node::spacer().width(Size::Percent(50)).id(id(2)),
        ])
        .gap(2)
        .pad_xy(1, 1);
        let tree = layout(&root, area(42, 5));
        // content: x 1..41, 40 wide
        assert_eq!(rect(&tree, 1), r(1, 1, 10, 3));
        assert_eq!(rect(&tree, 2), r(13, 1, 20, 3));
    }

    #[test]
    fn fit_children_measure_their_text() {
        let root = Node::row(vec![
            text("hello").id(id(1)),
            text("ab").id(id(2)),
            Node::spacer().id(id(3)),
        ]);
        let tree = layout(&root, area(30, 3));
        assert_eq!(rect(&tree, 1), r(0, 0, 5, 3));
        assert_eq!(rect(&tree, 2), r(5, 0, 2, 3));
        assert_eq!(rect(&tree, 3), r(7, 0, 23, 3));
    }

    #[test]
    fn column_fit_height_is_the_wrapped_row_count() {
        let root = Node::column(vec![
            text("aaa bbb ccc").id(id(1)),
            text("x").id(id(2)),
            Node::spacer().id(id(3)),
        ]);
        let tree = layout(&root, area(7, 10));
        assert_eq!(rect(&tree, 1), r(0, 0, 7, 2));
        assert_eq!(rect(&tree, 2), r(0, 2, 7, 1));
        assert_eq!(rect(&tree, 3), r(0, 3, 7, 7));
        let narrow = layout(&root, area(3, 10));
        assert_eq!(rect(&narrow, 1).h, 3);
        assert_eq!(rect(&narrow, 2).y, 3);
    }

    #[test]
    fn nested_row_in_column_with_mixed_sizes() {
        let root = Node::column(vec![
            Node::row(vec![
                text("title").id(id(11)),
                Node::spacer().id(id(12)),
                text("ok").id(id(13)),
            ])
            .h(1)
            .id(id(10)),
            Node::row(vec![
                Node::spacer().w(8).id(id(21)),
                Node::column(vec![
                    text("one").id(id(31)),
                    Node::spacer().height(Size::Flex(2)).id(id(32)),
                    text("two").id(id(33)),
                ])
                .width(Size::Flex(1))
                .id(id(30)),
            ])
            .height(Size::Flex(1))
            .id(id(20)),
            text("status line").h(1).id(id(40)),
        ]);
        let tree = layout(&root, area(30, 12));
        assert_eq!(rect(&tree, 10), r(0, 0, 30, 1));
        assert_eq!(rect(&tree, 11), r(0, 0, 5, 1));
        assert_eq!(rect(&tree, 12), r(5, 0, 23, 1));
        assert_eq!(rect(&tree, 13), r(28, 0, 2, 1));
        assert_eq!(rect(&tree, 20), r(0, 1, 30, 10));
        assert_eq!(rect(&tree, 21), r(0, 1, 8, 10));
        assert_eq!(rect(&tree, 30), r(8, 1, 22, 10));
        assert_eq!(rect(&tree, 31), r(8, 1, 22, 1));
        assert_eq!(rect(&tree, 32), r(8, 2, 22, 8));
        assert_eq!(rect(&tree, 33), r(8, 10, 22, 1));
        assert_eq!(rect(&tree, 40), r(0, 11, 30, 1));
    }

    #[test]
    fn min_and_max_constrain_flex_and_redistribute() {
        let root = Node::row(vec![
            Node::spacer().width(Size::Flex(1)).max_width(5).id(id(1)),
            Node::spacer().width(Size::Flex(1)).id(id(2)),
            Node::spacer().width(Size::Flex(1)).min_width(20).id(id(3)),
        ]);
        let tree = layout(&root, area(40, 1));
        assert_eq!(rect(&tree, 1).w, 5);
        assert_eq!(rect(&tree, 3).w, 20);
        assert_eq!(rect(&tree, 2).w, 15);
        assert_eq!(rect(&tree, 3).right(), 40);
    }

    #[test]
    fn min_and_max_apply_to_fixed_and_fit() {
        let root = Node::row(vec![
            Node::spacer().w(2).min_width(6).id(id(1)),
            text("a very long label").max_width(5).id(id(2)),
            text("x").min_width(4).id(id(3)),
        ]);
        let tree = layout(&root, area(40, 3));
        assert_eq!(rect(&tree, 1).w, 6);
        assert_eq!(rect(&tree, 2).w, 5);
        assert_eq!(rect(&tree, 3).w, 4);
        assert_eq!(rect(&tree, 2).h, 3);
        let tall = Node::column(vec![text("a b c d e f").max_height(2).id(id(1))]);
        let tree = layout(&tall, area(3, 20));
        assert_eq!(rect(&tree, 1).h, 2);
    }

    #[test]
    fn overflowing_fit_children_shrink_and_wrap() {
        let root = Node::row(vec![
            text("aaaaaaaaaa").id(id(1)),
            text("bbbbbbbbbb").id(id(2)),
        ]);
        let tree = layout(&root, area(14, 4));
        assert_eq!(rect(&tree, 1).w + rect(&tree, 2).w, 14);
        assert_eq!(rect(&tree, 1).w, 7);
        assert_eq!(rect(&tree, 2).x, 7);
        assert_eq!(rect(&tree, 1).h, 4);
    }

    #[test]
    fn fixed_children_are_cut_to_the_container() {
        let root = Node::row(vec![
            Node::spacer().w(8).id(id(1)),
            Node::spacer().w(8).id(id(2)),
        ]);
        let tree = layout(&root, area(12, 2));
        assert_eq!(rect(&tree, 1), r(0, 0, 8, 2));
        assert_eq!(rect(&tree, 2), r(8, 0, 4, 2));
    }

    #[test]
    fn justify_places_a_group_without_flex() {
        let children = |extra: Node| vec![extra, Node::spacer().w(3).id(id(2))];
        let build =
            |justify: Justify| Node::row(children(Node::spacer().w(2).id(id(1)))).justify(justify);
        let tree = layout(&build(Justify::Center), area(20, 1));
        assert_eq!(rect(&tree, 1).x, 7);
        assert_eq!(rect(&tree, 2).x, 9);
        let tree = layout(&build(Justify::End), area(20, 1));
        assert_eq!(rect(&tree, 2).right(), 20);
        let tree = layout(&build(Justify::SpaceBetween), area(20, 1));
        assert_eq!(rect(&tree, 1).x, 0);
        assert_eq!(rect(&tree, 2).right(), 20);
    }

    #[test]
    fn space_between_spreads_three_children_evenly() {
        let root = Node::row(vec![
            Node::spacer().w(2).id(id(1)),
            Node::spacer().w(2).id(id(2)),
            Node::spacer().w(2).id(id(3)),
        ])
        .justify(Justify::SpaceBetween);
        let tree = layout(&root, area(15, 1));
        assert_eq!(
            (rect(&tree, 1).x, rect(&tree, 2).x, rect(&tree, 3).x),
            (0, 7, 13)
        );
    }

    #[test]
    fn align_places_children_on_the_cross_axis() {
        let build = |align: Align| Node::row(vec![text("ab").h(2).id(id(1))]).align(align);
        let tree = layout(&build(Align::Start), area(10, 6));
        assert_eq!(rect(&tree, 1), r(0, 0, 2, 2));
        let tree = layout(&build(Align::Center), area(10, 6));
        assert_eq!(rect(&tree, 1), r(0, 2, 2, 2));
        let tree = layout(&build(Align::End), area(10, 6));
        assert_eq!(rect(&tree, 1), r(0, 4, 2, 2));
        let tree = layout(&build(Align::Stretch), area(10, 6));
        assert_eq!(rect(&tree, 1), r(0, 0, 2, 2));
    }

    #[test]
    fn align_self_overrides_and_fit_stretches_by_default() {
        let root = Node::column(vec![
            text("ab").id(id(1)),
            text("cd").align_self(Align::End).id(id(2)),
            text("ef").align_self(Align::Center).id(id(3)),
        ]);
        let tree = layout(&root, area(10, 5));
        assert_eq!(rect(&tree, 1), r(0, 0, 10, 1));
        assert_eq!(rect(&tree, 2), r(8, 1, 2, 1));
        assert_eq!(rect(&tree, 3), r(4, 2, 2, 1));
    }

    #[test]
    fn boxed_node_insets_its_child_by_frame_and_padding() {
        let root = Node::boxed(Border::Single, text("hi").id(id(2)))
            .pad(1)
            .id(id(1));
        let tree = layout(&root, area(12, 8));
        assert_eq!(rect(&tree, 1), r(0, 0, 12, 8));
        assert_eq!(
            rect(&tree, 2),
            r(2, 2, 8, 4),
            "a Fit child fills the box under Justify::Start"
        );
        let fit = Node::column(vec![
            Node::boxed(Border::Rounded, text("hello").id(id(2))).id(id(1)),
        ])
        .align(Align::Start);
        let tree = layout(&fit, area(30, 10));
        assert_eq!(rect(&tree, 1), r(0, 0, 7, 3));
        assert_eq!(rect(&tree, 2), r(1, 1, 5, 1));
        let none = Node::column(vec![
            Node::boxed(Border::None, text("hello").id(id(2))).id(id(1)),
        ])
        .align(Align::Start);
        let tree = layout(&none, area(30, 10));
        assert_eq!(rect(&tree, 1), r(0, 0, 5, 1));
    }

    #[test]
    fn boxed_title_widens_a_fit_box() {
        let title = vec![Span::plain("Settings")];
        let root = Node::column(vec![
            Node::boxed(Border::Single, text("x"))
                .title(title)
                .id(id(1)),
        ])
        .align(Align::Start);
        let tree = layout(&root, area(30, 10));
        assert_eq!(rect(&tree, 1).w, 12);
    }

    #[test]
    fn stack_layers_share_the_area_and_can_be_centred() {
        let root = Node::stack(vec![
            Node::spacer().id(id(1)),
            Node::boxed(Border::Single, text("popup"))
                .w(11)
                .h(3)
                .id(id(2)),
        ])
        .align(Align::Center)
        .justify(Justify::Center);
        let tree = layout(&root, area(31, 9));
        assert_eq!(rect(&tree, 1), r(0, 0, 31, 9));
        assert_eq!(rect(&tree, 2), r(10, 3, 11, 3));
    }

    #[test]
    fn stack_of_fit_children_stretches_to_the_area_by_default() {
        let root = Node::stack(vec![text("bg").id(id(1))]);
        let tree = layout(&root, area(9, 4));
        assert_eq!(rect(&tree, 1), r(0, 0, 9, 4));
    }

    #[test]
    fn zero_sized_area_does_not_panic_or_loop() {
        let root = Node::column(vec![
            text("some text here"),
            Node::row(vec![text("a"), Node::spacer()]),
        ]);
        let tree = layout(&root, area(0, 0));
        assert!(!tree.is_empty());
        let tree = layout(&root, area(1, 1));
        assert!(!tree.is_empty());
        assert_eq!(tree.root().map(|n| n.rect), Some(area(1, 1)));
    }

    #[test]
    fn scroll_shifts_its_child_and_reports_metrics() {
        let lines: Vec<Node> = (0..20)
            .map(|i| text(&format!("line {i}")).id(id(100 + i)))
            .collect();
        let state = crate::widgets::scroll::ScrollState::new();
        let root = Node::scroll(&state, Node::column(lines).id(id(2))).id(id(1));
        let tree = layout(&root, area(20, 5));
        let metrics = tree.scroll_metrics(id(1)).unwrap_or_default();
        assert_eq!(
            metrics,
            ScrollMetrics {
                content_height: 20,
                viewport_height: 5,
                offset: 0
            }
        );
        assert_eq!(rect(&tree, 2), r(0, 0, 20, 20));
        assert_eq!(rect(&tree, 104), r(0, 4, 20, 1));

        let mut state = crate::widgets::scroll::ScrollState::new();
        state.apply_metrics(metrics);
        state.scroll_by(7);
        let lines: Vec<Node> = (0..20)
            .map(|i| text(&format!("line {i}")).id(id(100 + i)))
            .collect();
        let root = Node::scroll(&state, Node::column(lines).id(id(2))).id(id(1));
        let tree = layout(&root, area(20, 5));
        assert_eq!(rect(&tree, 2).y, -7);
        assert_eq!(rect(&tree, 107), r(0, 0, 20, 1));
        assert_eq!(tree.scroll_metrics(id(1)).map(|m| m.offset), Some(7));
    }

    #[test]
    fn scroll_follow_tail_and_clamping() {
        let build = |state: &crate::widgets::scroll::ScrollState| {
            let lines: Vec<Node> = (0..12)
                .map(|i| text(&format!("{i}")).id(id(100 + i)))
                .collect();
            Node::scroll(state, Node::column(lines)).id(id(1))
        };
        let state = crate::widgets::scroll::ScrollState::following();
        let tree = layout(&build(&state), area(10, 5));
        assert_eq!(tree.scroll_metrics(id(1)).map(|m| m.offset), Some(7));
        assert_eq!(rect(&tree, 111), r(0, 4, 10, 1));
        let mut far = crate::widgets::scroll::ScrollState::new();
        far.apply_metrics(ScrollMetrics {
            content_height: 1000,
            viewport_height: 5,
            offset: 0,
        });
        far.scroll_by(900);
        let tree = layout(&build(&far), area(10, 5));
        assert_eq!(tree.scroll_metrics(id(1)).map(|m| m.offset), Some(7));
    }

    #[test]
    fn scrollbar_takes_a_column_only_when_the_content_overflows() {
        let state = crate::widgets::scroll::ScrollState::new();
        let lines = |n: usize| -> Vec<Node> {
            (0..n)
                .map(|i| text("abcdefghij").id(id(100 + i as u64)))
                .collect()
        };
        let tall = Node::scroll(&state, Node::column(lines(10)))
            .scrollbar(Style::new(), Style::new().bold())
            .id(id(1));
        let tree = layout(&tall, area(10, 4));
        assert_eq!(rect(&tree, 100).w, 9);
        let bar = tree.nodes().iter().find_map(|n| match &n.body {
            Body::Scroll { bar, .. } => *bar,
            _ => None,
        });
        assert_eq!(bar.map(|b| b.track), Some(r(9, 0, 1, 4)));
        let short = Node::scroll(&state, Node::column(lines(2)))
            .scrollbar(Style::new(), Style::new().bold())
            .id(id(1));
        let tree = layout(&short, area(10, 4));
        assert_eq!(rect(&tree, 100).w, 10);
        assert!(
            tree.nodes()
                .iter()
                .all(|n| !matches!(&n.body, Body::Scroll { bar: Some(_), .. }))
        );
    }

    #[test]
    fn scrolled_out_nodes_keep_their_rect_but_not_their_content() {
        let state = crate::widgets::scroll::ScrollState::new();
        let lines: Vec<Node> = (0..30).map(|i| text("row").id(id(100 + i))).collect();
        let tree = layout(
            &Node::scroll(&state, Node::column(lines)).id(id(1)),
            area(10, 3),
        );
        assert_eq!(rect(&tree, 129), r(0, 29, 10, 1));
        let drawn = tree
            .nodes()
            .iter()
            .filter(|n| matches!(n.body, Body::Text { .. }))
            .count();
        assert_eq!(drawn, 3);
    }

    #[test]
    fn hit_test_finds_the_topmost_visible_id() {
        let root = Node::column(vec![
            Node::row(vec![
                Node::spacer().w(5).id(id(2)),
                Node::spacer().id(id(3)),
            ])
            .h(2)
            .id(id(1)),
            Node::spacer().id(id(4)),
        ])
        .id(id(9));
        let tree = layout(&root, area(20, 6));
        assert_eq!(hit_test(&tree, 0, 0), Some(id(2)));
        assert_eq!(hit_test(&tree, 5, 1), Some(id(3)));
        assert_eq!(hit_test(&tree, 19, 1), Some(id(3)));
        assert_eq!(hit_test(&tree, 3, 2), Some(id(4)));
        assert_eq!(hit_test(&tree, 20, 0), None);
        assert_eq!(hit_test(&tree, 0, 6), None);
    }

    #[test]
    fn hit_test_falls_back_to_the_ancestor_and_prefers_later_siblings() {
        let root = Node::stack(vec![
            Node::spacer().id(id(1)),
            Node::spacer().w(4).h(2).id(id(2)).align_self(Align::Start),
            Node::column(vec![Node::spacer()]).w(2).h(1).id(id(3)),
        ])
        .align(Align::Start);
        let tree = layout(&root, area(10, 5));
        assert_eq!(
            hit_test(&tree, 0, 0),
            Some(id(3)),
            "topmost layer, ancestor id"
        );
        assert_eq!(hit_test(&tree, 3, 0), Some(id(2)));
        assert_eq!(hit_test(&tree, 8, 4), Some(id(1)));
    }

    #[test]
    fn hit_test_respects_the_scroll_viewport() {
        let state = crate::widgets::scroll::ScrollState::new();
        let lines: Vec<Node> = (0..10).map(|i| text("row").id(id(100 + i))).collect();
        let root = Node::column(vec![
            Node::scroll(&state, Node::column(lines)).h(3).id(id(1)),
            Node::spacer().id(id(2)),
        ]);
        let tree = layout(&root, area(10, 6));
        assert_eq!(hit_test(&tree, 0, 1), Some(id(101)));
        assert_eq!(
            hit_test(&tree, 0, 3),
            Some(id(2)),
            "rows below the viewport are not hit"
        );
        assert_eq!(tree.scroll_at(0, 1), Some(id(1)));
        assert_eq!(tree.scroll_at(0, 4), None);
    }

    #[test]
    fn nested_scrolls_report_the_innermost() {
        let state = crate::widgets::scroll::ScrollState::new();
        let inner_lines: Vec<Node> = (0..6).map(|_| text("in")).collect();
        let inner = Node::scroll(&state, Node::column(inner_lines))
            .h(3)
            .id(id(2));
        let outer = Node::scroll(&state, Node::column(vec![inner, text("tail")])).id(id(1));
        let tree = layout(&outer, area(10, 5));
        assert_eq!(tree.scroll_at(0, 1), Some(id(2)));
        assert_eq!(tree.scroll_at(0, 3), Some(id(1)));
    }

    #[test]
    fn text_rows_are_wrapped_to_the_content_width_and_ellipsised() {
        let wrapped = layout(&text("aaa bbb ccc"), area(7, 4));
        match &wrapped.nodes()[0].body {
            Body::Text { rows, .. } => assert_eq!(rows.len(), 2),
            other => panic!("{other:?}"),
        }
        let cut = Node::label("abcdefghij", Style::new())
            .wrap(WrapMode::NoWrap)
            .ellipsis(true);
        let tree = layout(&cut, area(6, 1));
        match &tree.nodes()[0].body {
            Body::Text { rows, .. } => assert_eq!(rows[0].text(), "abcde\u{2026}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn deep_trees_measure_each_text_once_per_width() {
        let mut node = text("one two three four five six seven eight nine ten");
        for _ in 0..40 {
            node = Node::column(vec![node]).pad(0);
        }
        let tree = layout(&node, area(12, 30));
        assert_eq!(tree.len(), 41);
        assert_eq!(tree.nodes()[40].rect.h, 5);
    }

    #[test]
    fn share_out_is_exact_and_stable() {
        assert_eq!(share_out(10, &[1, 1, 1]), vec![4, 3, 3]);
        assert_eq!(share_out(10, &[1, 3]), vec![3, 7]);
        assert_eq!(share_out(0, &[1, 2]), vec![0, 0]);
        assert_eq!(share_out(7, &[0, 1]), vec![0, 7]);
        for total in 0..40 {
            for weights in [[1i64, 1, 1], [2, 3, 5], [1, 0, 7]] {
                assert_eq!(share_out(total, &weights).iter().sum::<i32>(), total);
            }
        }
    }
}
