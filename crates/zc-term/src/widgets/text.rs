//! Styled paragraphs: a builder around [`Node::lines`] with the measurements a caller needs
//! before layout (how many rows the text takes at a width).
//!
//! A paragraph is a list of [`Line`]s; every line is a hard break from its neighbours and wraps
//! on its own. Wrapping is word wrap by default (see [`WrapMode`]); a paragraph that must stay on
//! one row uses [`WrapMode::NoWrap`] with [`Paragraph::ellipsis`].

use crate::cell::Style;
use crate::node::{Node, TextAlign};
use crate::theme::Theme;
use crate::wrap::{Line, Span, WrapMode, WrapOptions, truncate_spans, wrap_line};

/// A block of styled text.
#[derive(Clone, Debug, PartialEq)]
pub struct Paragraph {
    lines: Vec<Line>,
    wrap: WrapMode,
    align: TextAlign,
    tab_width: usize,
    ellipsis: bool,
}

impl Paragraph {
    /// A paragraph of one line of spans (`\n` inside a span is a hard break).
    pub fn new(spans: Vec<Span>) -> Paragraph {
        Paragraph::from_lines(vec![Line::new(spans)])
    }

    /// A paragraph of one style.
    pub fn plain(text: impl Into<String>, style: Style) -> Paragraph {
        Paragraph::new(vec![Span::new(text, style)])
    }

    /// A paragraph of ready-made lines.
    pub fn from_lines(lines: Vec<Line>) -> Paragraph {
        Paragraph {
            lines,
            wrap: WrapMode::Word,
            align: TextAlign::Left,
            tab_width: 4,
            ellipsis: false,
        }
    }

    /// A paragraph of rendered markdown, wrapped at `width` (see [`crate::markdown::render`]).
    pub fn from_markdown(markdown: &str, width: usize, theme: &Theme) -> Paragraph {
        Paragraph::from_lines(crate::markdown::render(markdown, width, theme))
    }

    /// Appends one more line (a hard break before it).
    pub fn push_line(mut self, line: Line) -> Paragraph {
        self.lines.push(line);
        self
    }

    /// Appends spans to the last line.
    pub fn push_spans(mut self, spans: impl IntoIterator<Item = Span>) -> Paragraph {
        match self.lines.last_mut() {
            Some(last) => last.spans.extend(spans),
            None => self.lines.push(Line::new(spans.into_iter().collect())),
        }
        self
    }

    /// Sets how rows wrap.
    pub fn wrap(mut self, mode: WrapMode) -> Paragraph {
        self.wrap = mode;
        self
    }

    /// Sets the horizontal placement of every row.
    pub fn align(mut self, align: TextAlign) -> Paragraph {
        self.align = align;
        self
    }

    /// Sets the distance between tab stops.
    pub fn tab_width(mut self, cells: usize) -> Paragraph {
        self.tab_width = cells;
        self
    }

    /// With [`WrapMode::NoWrap`], cuts rows that are too wide with an ellipsis.
    pub fn ellipsis(mut self, on: bool) -> Paragraph {
        self.ellipsis = on;
        self
    }

    /// The lines as given.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The rows the paragraph takes at `width` columns (no rows at width 0).
    pub fn rows(&self, width: usize) -> Vec<Line> {
        if width == 0 {
            return Vec::new();
        }
        let opts = WrapOptions {
            mode: self.wrap,
            tab_width: self.tab_width,
            trim_wrapped: true,
        };
        let mut rows: Vec<Line> = self
            .lines
            .iter()
            .flat_map(|line| wrap_line(line, width, &opts))
            .collect();
        if self.wrap == WrapMode::NoWrap && self.ellipsis {
            for row in &mut rows {
                row.spans = truncate_spans(&row.spans, width);
            }
        }
        rows
    }

    /// Number of rows at `width` columns.
    pub fn height(&self, width: usize) -> usize {
        self.rows(width).len()
    }

    /// The paragraph as a layout node (`Fit` size, filling the width it is given).
    pub fn into_node(self) -> Node {
        Node::lines(self.lines)
            .wrap(self.wrap)
            .text_align(self.align)
            .tab_width(self.tab_width)
            .ellipsis(self.ellipsis)
    }
}

/// A one-style paragraph as a node: the common case of a label that may wrap.
pub fn paragraph(text: impl Into<String>, style: Style) -> Node {
    Paragraph::plain(text, style).into_node()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{Attrs, Color};
    use crate::grid::Grid;
    use crate::layout::layout;
    use crate::node::Rect;
    use crate::paint::paint;

    fn dump(node: &Node, cols: u16, rows: u16) -> Vec<String> {
        let mut grid = Grid::new(cols, rows);
        paint(&layout(node, Rect::from_size(cols, rows)), &mut grid);
        grid.text_lines()
    }

    fn texts(rows: &[Line]) -> Vec<String> {
        rows.iter().map(Line::text).collect()
    }

    #[test]
    fn height_counts_wrapped_rows() {
        let p = Paragraph::plain("one two three four", Style::new());
        assert_eq!(p.height(18), 1);
        assert_eq!(p.height(9), 3);
        assert_eq!(p.height(4), 5);
        assert_eq!(p.height(0), 0);
        assert_eq!(texts(&p.rows(9)), vec!["one two", "three", "four"]);
        assert_eq!(texts(&p.rows(4)), vec!["one", "two", "thre", "e", "four"]);
    }

    #[test]
    fn lines_are_hard_breaks_and_empty_lines_count() {
        let p = Paragraph::from_lines(vec![
            Line::plain("a", Style::new()),
            Line::empty(),
            Line::plain("b c", Style::new()),
        ]);
        assert_eq!(p.height(10), 3);
        assert_eq!(texts(&p.rows(2)), vec!["a", "", "b", "c"]);
        let pushed = Paragraph::plain("x", Style::new()).push_line(Line::plain("y", Style::new()));
        assert_eq!(pushed.height(5), 2);
    }

    #[test]
    fn spans_keep_their_styles() {
        let bold = Style::new().bold();
        let p = Paragraph::new(vec![Span::plain("say "), Span::new("hello", bold)]);
        let rows = p.rows(20);
        assert_eq!(rows[0].spans.len(), 2);
        assert_eq!(rows[0].spans[1].style, bold);
        let more = p.push_spans([Span::plain("!")]);
        assert_eq!(more.rows(20)[0].text(), "say hello!");
    }

    #[test]
    fn nowrap_and_ellipsis() {
        let p = Paragraph::plain("abcdefghij", Style::new())
            .wrap(WrapMode::NoWrap)
            .ellipsis(true);
        assert_eq!(texts(&p.rows(6)), vec!["abcde\u{2026}"]);
        let clipped = Paragraph::plain("abcdefghij", Style::new()).wrap(WrapMode::NoWrap);
        assert_eq!(texts(&clipped.rows(6)), vec!["abcdefghij"]);
    }

    #[test]
    fn into_node_paints_with_alignment() {
        let node = Paragraph::plain("aa bb", Style::new())
            .align(TextAlign::Right)
            .into_node();
        assert_eq!(dump(&node, 4, 2), vec!["  aa", "  bb"]);
        assert_eq!(dump(&node, 6, 2), vec![" aa bb", ""]);
        let tabbed = Paragraph::plain("a\tb", Style::new())
            .tab_width(8)
            .into_node();
        assert_eq!(dump(&tabbed, 12, 1), vec!["a       b"]);
    }

    #[test]
    fn paragraph_helper_matches_a_plain_node() {
        let red = Style::new().fg(Color::Indexed(1));
        let mut grid = Grid::new(8, 1);
        paint(
            &layout(&paragraph("hi", red), Rect::from_size(8, 1)),
            &mut grid,
        );
        assert_eq!(grid.text_lines(), vec!["hi"]);
        assert_eq!(grid.cell(0, 0).map(|c| c.style), Some(red));
    }

    #[test]
    fn markdown_paragraph_is_prewrapped() {
        let theme = Theme::dark();
        let p = Paragraph::from_markdown("**bold** words here", 8, &theme);
        assert_eq!(texts(p.lines()), vec!["bold", "words", "here"]);
        let first = &p.lines()[0];
        assert!(first.spans[0].style.attrs.contains(Attrs::BOLD));
        assert_eq!(dump(&p.into_node(), 8, 3), vec!["bold", "words", "here"]);
    }
}
