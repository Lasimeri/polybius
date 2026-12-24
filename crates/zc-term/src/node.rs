//! The immediate-mode element tree.
//!
//! Each frame the application builds a [`Node`] tree from its state, [`crate::layout::layout`]
//! assigns rectangles and [`crate::paint::paint`] writes cells into the grid. Nothing in a tree
//! outlives the frame, and widget state lives in plain structs owned by the application (see
//! `widgets/`). This replaces the React element tree (`box`, `text`, `scrollbox`, `textarea`,
//! `markdown`) of the TypeScript renderer.
//!
//! Sizes: every node has a [`Size`] for each axis. `Fixed(n)` is `n` cells, `Percent(p)` is `p`
//! per cent of the parent's content box, `Flex(g)` shares what the siblings leave over in
//! proportion to `g` (on the cross axis it means "fill"), `Fit` measures the content. Min and max
//! constraints are applied last. A container lays children out along its main axis (row:
//! horizontal, column: vertical) separated by `gap`, positioned by `justify`, and places them
//! across by `align` (unless a child sets `align_self`).

use std::fmt;
use std::rc::Rc;

use crate::cell::Style;
use crate::paint::Canvas;
use crate::widgets::scroll::ScrollState;
use crate::wrap::{Line, Span, WrapMode};

/// A caller-chosen identifier used for hit testing and for finding a node's rectangle after
/// layout. Ids need not be unique, but lookups return the first match in tree order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u64);

/// A rectangle of cells. Coordinates are signed because the content of a scroll node starts
/// above the screen when it is scrolled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    /// Column of the left edge.
    pub x: i32,
    /// Row of the top edge.
    pub y: i32,
    /// Width in columns (never negative).
    pub w: i32,
    /// Height in rows (never negative).
    pub h: i32,
}

impl Rect {
    /// A rectangle; a negative width or height becomes 0.
    pub fn new<T: Into<i32>>(x: T, y: T, w: T, h: T) -> Rect {
        Rect {
            x: x.into(),
            y: y.into(),
            w: w.into().max(0),
            h: h.into().max(0),
        }
    }

    /// The rectangle at the origin of a `cols` by `rows` screen.
    pub fn from_size(cols: u16, rows: u16) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: i32::from(cols),
            h: i32::from(rows),
        }
    }

    /// One past the rightmost column.
    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    /// One past the bottom row.
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    /// True when the rectangle has no cells.
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    /// True when the cell `(x, y)` lies inside.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// The overlap of two rectangles (empty when they do not touch).
    pub fn intersect(&self, other: &Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Rect {
            x,
            y,
            w: (right - x).max(0),
            h: (bottom - y).max(0),
        }
    }

    /// The rectangle shrunk by `edges` on every side (never below 0 by 0).
    pub fn inset(&self, edges: Edges) -> Rect {
        let left = i32::from(edges.left);
        let top = i32::from(edges.top);
        Rect {
            x: self.x + left,
            y: self.y + top,
            w: (self.w - left - i32::from(edges.right)).max(0),
            h: (self.h - top - i32::from(edges.bottom)).max(0),
        }
    }
}

/// Space on each side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    /// Rows above.
    pub top: u16,
    /// Columns to the right.
    pub right: u16,
    /// Rows below.
    pub bottom: u16,
    /// Columns to the left.
    pub left: u16,
}

impl Edges {
    /// No space.
    pub const NONE: Edges = Edges {
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
    };

    /// `n` on every side.
    pub const fn all(n: u16) -> Edges {
        Edges {
            top: n,
            right: n,
            bottom: n,
            left: n,
        }
    }

    /// `x` left and right, `y` above and below.
    pub const fn xy(x: u16, y: u16) -> Edges {
        Edges {
            top: y,
            right: x,
            bottom: y,
            left: x,
        }
    }

    /// Left plus right.
    pub fn horizontal(&self) -> i32 {
        i32::from(self.left) + i32::from(self.right)
    }

    /// Top plus bottom.
    pub fn vertical(&self) -> i32 {
        i32::from(self.top) + i32::from(self.bottom)
    }
}

/// A size along one axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// Exactly this many cells.
    Fixed(u16),
    /// This per cent of the parent's content size on the axis.
    Percent(u8),
    /// A share of the space the siblings leave over (weight; on a cross axis: fill).
    Flex(u16),
    /// As large as the content needs.
    Fit,
}

/// Placement across the main axis of a container (and the offset on a cross axis).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// Against the start edge.
    Start,
    /// Centred.
    Center,
    /// Against the end edge.
    End,
    /// `Fit` children fill the cross axis (the default); others sit at the start.
    Stretch,
}

/// Placement of children along the main axis when no child takes the free space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    /// Packed at the start.
    Start,
    /// Packed in the middle.
    Center,
    /// Packed at the end.
    End,
    /// First at the start, last at the end, the rest spread evenly.
    SpaceBetween,
}

/// The frame of a [`Node::boxed`] node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Border {
    /// No frame (the node only adds padding and background).
    None,
    /// `┌─┐│└┘`.
    Single,
    /// `╭─╮│╰╯`.
    Rounded,
    /// `┏━┓┃┗┛`.
    Heavy,
}

impl Border {
    /// Cells the frame takes on each side (0 or 1).
    pub fn thickness(self) -> i32 {
        i32::from(self != Border::None)
    }
}

/// Horizontal placement of text rows inside a text node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    /// Flush left.
    Left,
    /// Centred.
    Center,
    /// Flush right.
    Right,
}

/// The paint callback of [`Node::custom`].
#[derive(Clone)]
pub struct Painter(pub Rc<dyn Fn(&mut Canvas<'_>)>);

impl fmt::Debug for Painter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Painter")
    }
}

/// The payload of a text node.
#[derive(Clone, Debug, PartialEq)]
pub struct TextBody {
    /// The rows of text; every [`Line`] is a hard break from its neighbours.
    pub lines: Vec<Line>,
    /// How rows wrap.
    pub wrap: WrapMode,
    /// Horizontal placement of each wrapped row.
    pub align: TextAlign,
    /// Distance between tab stops.
    pub tab_width: usize,
    /// With [`WrapMode::NoWrap`], cut a row that is too wide with an ellipsis instead of clipping.
    pub ellipsis: bool,
    /// The style of the dots of a row that
    /// [`LayoutOptions::middle_cut`](crate::layout::LayoutOptions::middle_cut) cuts; `None`: that
    /// of the last cluster before them. Without that option it says nothing.
    pub dots: Option<Style>,
}

/// The payload of a table node.
#[derive(Clone, Debug, PartialEq)]
pub struct TableBody {
    /// The cells, row by row; a row may have fewer cells than the widest one.
    pub rows: Vec<Vec<Line>>,
    /// Style of the lines around and between the cells.
    pub line: Style,
}

/// The payload of a boxed node.
#[derive(Clone, Debug)]
pub struct BoxBody {
    /// The frame.
    pub border: Border,
    /// Style of the frame glyphs and the title.
    pub border_style: Style,
    /// Text set into the top edge.
    pub title: Vec<Span>,
    /// The single child, laid out inside the frame and padding.
    pub child: Box<Node>,
}

/// The payload of a scroll node.
#[derive(Clone, Debug)]
pub struct ScrollBody {
    /// The scrolled content, laid out as tall as it needs at the viewport's width.
    pub child: Box<Node>,
    /// The offset (rows hidden above the viewport) the state held when the node was built.
    pub offset: usize,
    /// True when the viewport sticks to the bottom of the content.
    pub follow_tail: bool,
    /// The scrollbar styles `(track, thumb)`; `None` hides the scrollbar.
    pub scrollbar: Option<(Style, Style)>,
    /// Whether the bar of [`LayoutOptions::bar_arrows`](crate::layout::LayoutOptions::bar_arrows)
    /// has its arrows in this box; without that option it says nothing.
    pub arrows: bool,
}

/// What a node is.
#[derive(Clone, Debug)]
pub enum Kind {
    /// Children left to right.
    Row(Vec<Node>),
    /// Children top to bottom.
    Column(Vec<Node>),
    /// Children on top of each other (later children paint over earlier ones).
    Stack(Vec<Node>),
    /// Styled text.
    Text(TextBody),
    /// Cells in a full grid of lines.
    Table(TableBody),
    /// A frame around one child.
    Boxed(BoxBody),
    /// A vertically scrolling viewport.
    Scroll(ScrollBody),
    /// Empty space.
    Spacer,
    /// Drawn by a callback.
    Custom(Painter),
}

/// One element of the tree.
#[derive(Clone, Debug)]
pub struct Node {
    /// What the node is.
    pub kind: Kind,
    /// Size on the horizontal axis.
    pub width: Size,
    /// Size on the vertical axis.
    pub height: Size,
    /// Smallest outer width in cells.
    pub min_width: u16,
    /// Largest outer width in cells.
    pub max_width: u16,
    /// Smallest outer height in cells.
    pub min_height: u16,
    /// Largest outer height in cells.
    pub max_height: u16,
    /// Space between the node's edge (inside the frame) and its content.
    pub padding: Edges,
    /// Cells between consecutive children of a row or column.
    pub gap: u16,
    /// Cross-axis placement of the children (horizontal placement in a stack).
    pub align: Align,
    /// Main-axis placement of the children (vertical placement in a stack).
    pub justify: Justify,
    /// Overrides the parent's `align` for this node.
    pub align_self: Option<Align>,
    /// Identifier for hit testing and rectangle lookup.
    pub id: Option<NodeId>,
    /// Background style painted over the node's whole rectangle before its content.
    pub fill: Option<Style>,
}

impl Node {
    fn with_kind(kind: Kind) -> Node {
        Node {
            kind,
            width: Size::Fit,
            height: Size::Fit,
            min_width: 0,
            max_width: u16::MAX,
            min_height: 0,
            max_height: u16::MAX,
            padding: Edges::NONE,
            gap: 0,
            align: Align::Stretch,
            justify: Justify::Start,
            align_self: None,
            id: None,
            fill: None,
        }
    }

    /// Children left to right.
    pub fn row(children: Vec<Node>) -> Node {
        Node::with_kind(Kind::Row(children))
    }

    /// Children top to bottom.
    pub fn column(children: Vec<Node>) -> Node {
        Node::with_kind(Kind::Column(children))
    }

    /// Children on top of each other, all given the same area (see `align` and `justify`).
    pub fn stack(children: Vec<Node>) -> Node {
        Node::with_kind(Kind::Stack(children))
    }

    /// One paragraph of styled text (`\n` in a span is a hard break). Word wrap, left aligned.
    pub fn text(spans: Vec<Span>) -> Node {
        Node::lines(vec![Line::new(spans)])
    }

    /// Several rows of text; every [`Line`] is a hard break from its neighbours.
    pub fn lines(lines: Vec<Line>) -> Node {
        Node::with_kind(Kind::Text(TextBody {
            lines,
            wrap: WrapMode::Word,
            align: TextAlign::Left,
            tab_width: 4,
            ellipsis: false,
            dots: None,
        }))
    }

    /// One paragraph of text in a single style.
    pub fn label(text: impl Into<String>, style: Style) -> Node {
        Node::text(vec![Span::new(text, style)])
    }

    /// A table: `rows` of cells, each wrapped by words in its column, in a full grid of single lines
    /// in the style `line`. The columns share the whole width; in a width too narrow for one cell a
    /// column the grid is cut at the right. Its height follows from its width, as that of a text;
    /// [`LayoutOptions::exact_shares`](crate::layout::LayoutOptions::exact_shares) never presses it
    /// down.
    pub fn table(rows: Vec<Vec<Line>>, line: Style) -> Node {
        Node::with_kind(Kind::Table(TableBody { rows, line }))
    }

    /// A frame around `child`. Use [`Node::title`] and [`Node::border_style`] to set the title
    /// and the frame colours.
    pub fn boxed(border: Border, child: Node) -> Node {
        Node::with_kind(Kind::Boxed(BoxBody {
            border,
            border_style: Style::new(),
            title: Vec::new(),
            child: Box::new(child),
        }))
    }

    /// A vertical viewport onto `child` starting at the offset held by `state`. After layout, give
    /// the measured sizes back with [`ScrollState::apply_metrics`] (see
    /// [`crate::layout::LayoutTree::scroll_metrics`]). Give the node an [`Node::id`] to look them
    /// up. Defaults to `Flex(1)` on both axes.
    pub fn scroll(state: &ScrollState, child: Node) -> Node {
        let mut node = Node::with_kind(Kind::Scroll(ScrollBody {
            child: Box::new(child),
            offset: state.offset(),
            follow_tail: state.follow_tail(),
            scrollbar: None,
            arrows: true,
        }));
        node.width = Size::Flex(1);
        node.height = Size::Flex(1);
        node
    }

    /// Empty space that grows (`Flex(1)` on both axes). Override one axis for fixed spacing.
    pub fn spacer() -> Node {
        let mut node = Node::with_kind(Kind::Spacer);
        node.width = Size::Flex(1);
        node.height = Size::Flex(1);
        node
    }

    /// A node drawn by `painter`, which receives a [`Canvas`] clipped to the node's rectangle. It
    /// has no content size: give it a size with [`Node::width`] and [`Node::height`].
    pub fn custom(painter: impl Fn(&mut Canvas<'_>) + 'static) -> Node {
        Node::with_kind(Kind::Custom(Painter(Rc::new(painter))))
    }

    /// Sets the width.
    pub fn width(mut self, size: Size) -> Node {
        self.width = size;
        self
    }

    /// Sets the height.
    pub fn height(mut self, size: Size) -> Node {
        self.height = size;
        self
    }

    /// Fixed width in cells.
    pub fn w(self, cells: u16) -> Node {
        self.width(Size::Fixed(cells))
    }

    /// Fixed height in cells.
    pub fn h(self, cells: u16) -> Node {
        self.height(Size::Fixed(cells))
    }

    /// Flex weight on both axes.
    pub fn flex(mut self, weight: u16) -> Node {
        self.width = Size::Flex(weight);
        self.height = Size::Flex(weight);
        self
    }

    /// Smallest outer width.
    pub fn min_width(mut self, cells: u16) -> Node {
        self.min_width = cells;
        self
    }

    /// Largest outer width.
    pub fn max_width(mut self, cells: u16) -> Node {
        self.max_width = cells;
        self
    }

    /// Smallest outer height.
    pub fn min_height(mut self, cells: u16) -> Node {
        self.min_height = cells;
        self
    }

    /// Largest outer height.
    pub fn max_height(mut self, cells: u16) -> Node {
        self.max_height = cells;
        self
    }

    /// Sets the padding.
    pub fn padding(mut self, edges: Edges) -> Node {
        self.padding = edges;
        self
    }

    /// The same padding `n` on every side.
    pub fn pad(self, n: u16) -> Node {
        self.padding(Edges::all(n))
    }

    /// Padding `x` left and right, `y` above and below.
    pub fn pad_xy(self, x: u16, y: u16) -> Node {
        self.padding(Edges::xy(x, y))
    }

    /// Cells between children.
    pub fn gap(mut self, cells: u16) -> Node {
        self.gap = cells;
        self
    }

    /// Cross-axis placement of the children.
    pub fn align(mut self, align: Align) -> Node {
        self.align = align;
        self
    }

    /// Main-axis placement of the children.
    pub fn justify(mut self, justify: Justify) -> Node {
        self.justify = justify;
        self
    }

    /// This node's own cross-axis placement inside its parent.
    pub fn align_self(mut self, align: Align) -> Node {
        self.align_self = Some(align);
        self
    }

    /// Sets the identifier.
    pub fn id(mut self, id: NodeId) -> Node {
        self.id = Some(id);
        self
    }

    /// Paints `style` as the background of the whole rectangle.
    pub fn fill(mut self, style: Style) -> Node {
        self.fill = Some(style);
        self
    }

    /// Boxed nodes: the title text set into the top edge.
    pub fn title(mut self, title: Vec<Span>) -> Node {
        if let Kind::Boxed(body) = &mut self.kind {
            body.title = title;
        }
        self
    }

    /// Boxed nodes: the style of the frame and the title.
    pub fn border_style(mut self, style: Style) -> Node {
        if let Kind::Boxed(body) = &mut self.kind {
            body.border_style = style;
        }
        self
    }

    /// Text nodes: how rows wrap.
    pub fn wrap(mut self, mode: WrapMode) -> Node {
        if let Kind::Text(body) = &mut self.kind {
            body.wrap = mode;
        }
        self
    }

    /// Text nodes: horizontal placement of each row.
    pub fn text_align(mut self, align: TextAlign) -> Node {
        if let Kind::Text(body) = &mut self.kind {
            body.align = align;
        }
        self
    }

    /// Text nodes: distance between tab stops.
    pub fn tab_width(mut self, cells: usize) -> Node {
        if let Kind::Text(body) = &mut self.kind {
            body.tab_width = cells;
        }
        self
    }

    /// Text nodes without wrapping: cut too-wide rows with an ellipsis.
    pub fn ellipsis(mut self, on: bool) -> Node {
        if let Kind::Text(body) = &mut self.kind {
            body.ellipsis = on;
        }
        self
    }

    /// Text nodes with [`ellipsis`](Self::ellipsis): the style of the dots of
    /// [`LayoutOptions::middle_cut`](crate::layout::LayoutOptions::middle_cut), for a text whose
    /// pieces have styles of their own. Changes nothing without that option.
    pub fn dots(mut self, style: Style) -> Node {
        if let Kind::Text(body) = &mut self.kind {
            body.dots = Some(style);
        }
        self
    }

    /// Scroll nodes: shows a one-column scrollbar at the right edge while the content overflows.
    pub fn scrollbar(mut self, track: Style, thumb: Style) -> Node {
        if let Kind::Scroll(body) = &mut self.kind {
            body.scrollbar = Some((track, thumb));
        }
        self
    }

    /// Scroll nodes: the bar of
    /// [`LayoutOptions::bar_arrows`](crate::layout::LayoutOptions::bar_arrows) has no arrows here,
    /// its thumb runs over the whole height. Changes nothing without that option.
    pub fn bar_without_arrows(mut self) -> Node {
        if let Kind::Scroll(body) = &mut self.kind {
            body.arrows = false;
        }
        self
    }

    /// The children of a row, column or stack (empty for other kinds); a boxed or scroll node
    /// reports its single child.
    pub fn children(&self) -> &[Node] {
        match &self.kind {
            Kind::Row(children) | Kind::Column(children) | Kind::Stack(children) => children,
            Kind::Boxed(body) => std::slice::from_ref(&body.child),
            Kind::Scroll(body) => std::slice::from_ref(&body.child),
            _ => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_arithmetic() {
        let a = Rect::new(2, 3, 10, 4);
        assert_eq!((a.right(), a.bottom()), (12, 7));
        assert!(a.contains(2, 3) && a.contains(11, 6));
        assert!(!a.contains(12, 3) && !a.contains(2, 7) && !a.contains(1, 3));
        let b = Rect::new(8, 5, 10, 10);
        assert_eq!(a.intersect(&b), Rect::new(8, 5, 4, 2));
        assert!(a.intersect(&Rect::new(20, 20, 3, 3)).is_empty());
        assert_eq!(Rect::new(0, 0, -3, 5).w, 0);
        assert_eq!(Rect::from_size(80, 24), Rect::new(0, 0, 80, 24));
    }

    #[test]
    fn inset_never_goes_negative() {
        let r = Rect::new(1, 1, 6, 3);
        assert_eq!(r.inset(Edges::all(1)), Rect::new(2, 2, 4, 1));
        assert_eq!(r.inset(Edges::all(5)).w, 0);
        assert_eq!(r.inset(Edges::all(5)).h, 0);
        assert_eq!(Edges::xy(2, 1).horizontal(), 4);
        assert_eq!(Edges::xy(2, 1).vertical(), 2);
    }

    #[test]
    fn builders_set_the_documented_fields() {
        let node = Node::column(vec![Node::spacer()])
            .w(10)
            .height(Size::Percent(50))
            .min_width(3)
            .max_height(9)
            .pad_xy(2, 1)
            .gap(1)
            .align(Align::Center)
            .justify(Justify::SpaceBetween)
            .align_self(Align::End)
            .id(NodeId(7))
            .fill(Style::new().bold());
        assert_eq!(node.width, Size::Fixed(10));
        assert_eq!(node.height, Size::Percent(50));
        assert_eq!((node.min_width, node.max_height), (3, 9));
        assert_eq!(node.padding, Edges::xy(2, 1));
        assert_eq!(node.gap, 1);
        assert_eq!(node.align, Align::Center);
        assert_eq!(node.justify, Justify::SpaceBetween);
        assert_eq!(node.align_self, Some(Align::End));
        assert_eq!(node.id, Some(NodeId(7)));
        assert_eq!(node.fill, Some(Style::new().bold()));
        assert_eq!(node.children().len(), 1);
    }

    #[test]
    fn kind_specific_builders_ignore_other_kinds() {
        let row = Node::row(vec![])
            .title(vec![Span::plain("x")])
            .wrap(WrapMode::Char);
        assert!(matches!(row.kind, Kind::Row(_)));
        let boxed = Node::boxed(Border::Rounded, Node::spacer())
            .title(vec![Span::plain("t")])
            .border_style(Style::new().dim());
        match &boxed.kind {
            Kind::Boxed(body) => {
                assert_eq!(body.title, vec![Span::plain("t")]);
                assert_eq!(body.border_style, Style::new().dim());
            }
            other => panic!("not boxed: {other:?}"),
        }
        let text = Node::label("hi", Style::new())
            .wrap(WrapMode::NoWrap)
            .text_align(TextAlign::Right)
            .tab_width(8)
            .ellipsis(true);
        match &text.kind {
            Kind::Text(body) => {
                assert_eq!(body.wrap, WrapMode::NoWrap);
                assert_eq!(body.align, TextAlign::Right);
                assert_eq!((body.tab_width, body.ellipsis), (8, true));
            }
            other => panic!("not text: {other:?}"),
        }
    }

    #[test]
    fn scroll_takes_offset_and_follow_flag_from_the_state() {
        let mut state = ScrollState::new();
        state.set_follow_tail(true);
        let node =
            Node::scroll(&state, Node::spacer()).scrollbar(Style::new(), Style::new().bold());
        match &node.kind {
            Kind::Scroll(body) => {
                assert!(body.follow_tail);
                assert_eq!(body.offset, 0);
                assert!(body.scrollbar.is_some());
            }
            other => panic!("not scroll: {other:?}"),
        }
        assert_eq!(node.width, Size::Flex(1));
    }

    #[test]
    fn spacer_and_flex_default_to_growing() {
        let spacer = Node::spacer();
        assert_eq!(
            (spacer.width, spacer.height),
            (Size::Flex(1), Size::Flex(1))
        );
        let node = Node::row(vec![]).flex(3);
        assert_eq!((node.width, node.height), (Size::Flex(3), Size::Flex(3)));
        assert_eq!(Border::None.thickness(), 0);
        assert_eq!(Border::Heavy.thickness(), 1);
    }

    #[test]
    fn custom_nodes_hold_a_clonable_painter() {
        let node = Node::custom(|_canvas| {}).w(3).h(1);
        let copy = node.clone();
        assert!(matches!(copy.kind, Kind::Custom(_)));
        assert_eq!(
            format!("{:?}", Painter(Rc::new(|_c: &mut Canvas<'_>| {}))),
            "Painter"
        );
    }
}
