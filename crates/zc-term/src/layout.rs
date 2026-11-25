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
    Align, Border, Edges, Justify, Kind, Node, NodeId, Painter, Rect, Size, TextAlign, TextBody,
};
use crate::widgets::scroll::ScrollMetrics;
use crate::wrap::{Line, Span, WrapMode, WrapOptions, natural_width, truncate_spans, wrap_line};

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

/// A scrollbar to paint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollBar {
    /// The one-column track.
    pub track: Rect,
    /// Style of the track glyphs.
    pub track_style: Style,
    /// Style of the thumb glyphs.
    pub thumb_style: Style,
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
    let mut ctx = Ctx::default();
    ctx.place(root, area, area, None);
    LayoutTree { nodes: ctx.nodes }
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

#[derive(Default)]
struct Ctx {
    nodes: Vec<LNode>,
    widths: HashMap<usize, i32>,
    heights: HashMap<(usize, i32), i32>,
    wraps: HashMap<(usize, i32), Rc<Vec<Line>>>,
}

fn key(node: &Node) -> usize {
    node as *const Node as usize
}

impl Ctx {
    // ---- measuring ----

    /// Wrapped rows of a text node for a content width (no rows at width 0).
    fn text_rows(&mut self, node: &Node, body: &TextBody, width: i32) -> Rc<Vec<Line>> {
        if let Some(rows) = self.wraps.get(&(key(node), width)) {
            return rows.clone();
        }
        let rows: Vec<Line> = if width <= 0 {
            Vec::new()
        } else {
            let opts = text_options(body);
            let cols = width as usize;
            let mut rows: Vec<Line> = body
                .lines
                .iter()
                .flat_map(|line| wrap_line(line, cols, &opts))
                .collect();
            if body.wrap == WrapMode::NoWrap && body.ellipsis {
                for row in &mut rows {
                    row.spans = truncate_spans(&row.spans, cols);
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
                    .map(|line| natural_width(&line.spans, body.tab_width))
                    .max()
                    .unwrap_or(0);
                extras_w(node) + widest as i32
            }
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
