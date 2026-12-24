//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-section-header.tsx`: the header row of a
//! sidebar section, which folds the section on a click.
//!
//! The React component becomes a view value; the click (`onToggle`, which does not reach the row
//! behind it) is the screen's, on the whole row.

use zc_term::node::{Edges, Node};

use crate::app_components::{cells, cut_text_node};
use crate::app_sidebar_layout::SIDEBAR_CONTENT_WIDTH;
use crate::theme::PaletteColor;

const EXPANDED_MARKER: &str = "\u{25bc}";
const COLLAPSED_MARKER: &str = "\u{25b6}";

/// The header row: one row of [`SIDEBAR_CONTENT_WIDTH`] columns, bold, not wrapped, cut when it
/// is too long, not selectable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarSectionHeader {
    /// Marker and title.
    pub text: String,
    /// The colour.
    pub fg: PaletteColor,
    /// Bold.
    pub bold: bool,
    /// The row's width.
    pub width: usize,
}

/// `SidebarSectionHeader`.
pub fn sidebar_section_header(title: &str, expanded: bool) -> SidebarSectionHeader {
    let marker = if expanded {
        EXPANDED_MARKER
    } else {
        COLLAPSED_MARKER
    };
    SidebarSectionHeader {
        text: format!("{marker} {title}"),
        fg: PaletteColor::Text,
        bold: true,
        width: SIDEBAR_CONTENT_WIDTH,
    }
}

/// The element tree of the header.
pub fn sidebar_section_header_node(view: &SidebarSectionHeader) -> Node {
    cut_text_node(&view.text, view.fg, view.bold).w(cells(view.width))
}

/// The element tree of a section: its header and `rows`, one free row above, never smaller than
/// what is in it.
pub(crate) fn section_node(header: &SidebarSectionHeader, rows: Vec<Node>) -> Node {
    let mut children = vec![sidebar_section_header_node(header)];
    children.extend(rows);
    let mut above = Edges::NONE;
    above.top = 1;
    Node::column(children).padding(above).flex(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t18/subagent_view_probe.out, the `section` lines hold this row in both states; the
    /// style is the probe's `header` line.
    #[test]
    fn the_row_is_the_originals() {
        let expected = include_str!("../../../lanes/t18/subagent_view_probe.out")
            .lines()
            .find_map(|line| line.strip_prefix("header\t"))
            .unwrap();
        let rows = [true, false].map(|expanded| {
            let row = sidebar_section_header("Title", expanded);
            serde_json::json!([row.text, row.fg.hex(), row.bold, row.width])
        });
        assert_eq!(serde_json::to_string(&rows).unwrap(), expected);
    }
}
