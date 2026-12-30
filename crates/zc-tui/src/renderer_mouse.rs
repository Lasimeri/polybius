//! The sixth piece of the renderer, a file of the port's own, part 6a: which scrolling area lies
//! under the mouse, and the wheel over it. The original has no such file; there its terminal
//! library does this.
//!
//! THE ORIGINAL'S HANDLERS OF THE MOUSE ARE NOT READ. The one search for them was declined at the
//! permission prompt and was not repeated; whether it may run is the owner's word. So the three
//! targets here are THE PORT'S OWN PLACES that make a scrolling node, AND NO LIST OF THE
//! ORIGINAL'S. The clicks, with ids given anew for each screen and a pointer that keeps the
//! element that was pressed, are part 6b and wait for that search.
//!
//! THE WAY OF A WHEEL. The two views that make a scrolling node give it one of the two ids below.
//! While the laid-out tree lives, the parts of the screen take a [`TuiMouseMap`] from it: the
//! visible rectangle of each area, in paint order, where the last one that holds a cell wins. Each
//! screen replaces the map. A report of the terminal goes from the reading thread to the
//! interface's thread as a call of the application, and becomes a [`TuiMouseAct`] there.
//! - The map can be one frame ahead of what the terminal shows, because a screen is laid out before
//!   it is written.
//! - `ScrollState::handle_mouse` answers `true` for every wheel, moved or not. So the offset before
//!   and behind it decides whether a new frame is asked for, not that answer.
//! - Where two nodes of one tree carry one id, the map takes the last one in paint order. That is a
//!   fault of the tree and no rule of the map.
//!
//! DROPPED: presses, releases, drags and moves, of every button. Who switches the terminal's
//! reports on is the maker of the renderer, the last piece.
//!
//! There is no thread, no clock and no lock here. No type holds a text of a user.

use zc_term::event::{MouseEvent, MouseKind};
use zc_term::layout::{LNode, LayoutTree};
use zc_term::node::{NodeId, Rect};

/// The id of the content pane's scrolling node. One id is enough because a tree holds one content
/// pane: the main transcript or that of a child session. WHERE THE TWO EVER STAND SIDE BY SIDE
/// THIS ID IS WRONG, and the test `a_screen_has_one_content_pane` of `renderer_screen.rs` says so:
/// each tree of a screen holds this id once.
pub(crate) const CONTENT_PANE_ID: NodeId = NodeId(1);
/// The id of the scrolling node of the sidebar's list of subagents.
pub(crate) const DIRECTORY_ID: NodeId = NodeId(2);

/// An area of the screen that the wheel scrolls. It holds a place alone, never a text of a user.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TuiMouseTarget {
    /// The main transcript.
    Transcript,
    /// The transcript of the child session that is shown.
    SubagentTranscript,
    /// The sidebar's list of subagents.
    Directory,
}

/// Where the areas of a laid-out screen can be seen.
#[derive(Default)]
pub(crate) struct TuiMouseMap {
    /// In paint order.
    areas: Vec<(Rect, TuiMouseTarget)>,
}

impl TuiMouseMap {
    /// The map of `tree`; `ids` says which area each id stands for.
    pub(crate) fn of(tree: &LayoutTree, ids: &[(NodeId, TuiMouseTarget)]) -> TuiMouseMap {
        let area = |node: &LNode| {
            let (_, target) = ids.iter().find(|(id, _)| node.id == Some(*id))?;
            Some((node.rect.intersect(&node.clip), *target))
        };
        TuiMouseMap {
            areas: tree.nodes().iter().filter_map(area).collect(),
        }
    }

    /// The uppermost area that shows at the cell `(x, y)`.
    pub(crate) fn at(&self, x: u16, y: u16) -> Option<TuiMouseTarget> {
        let (x, y) = (i32::from(x), i32::from(y));
        let mut from_above = self.areas.iter().rev();
        from_above
            .find(|(shows, _)| shows.contains(x, y))
            .map(|(_, target)| *target)
    }
}

/// What a report of the mouse asks for.
pub(crate) enum TuiMouseAct {
    /// The wheel over an area.
    Wheel(TuiMouseTarget, MouseEvent),
}

impl TuiMouseAct {
    /// What `event` asks for on the screen of `map`; `None` where nothing is to be done.
    pub(crate) fn of(event: MouseEvent, map: &TuiMouseMap) -> Option<TuiMouseAct> {
        match event.kind {
            MouseKind::ScrollUp | MouseKind::ScrollDown => {
                let target = map.at(event.x, event.y)?;
                Some(TuiMouseAct::Wheel(target, event))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use zc_term::layout::layout_with;
    use zc_term::node::{Node, Size};
    use zc_term::widgets::scroll::{ScrollMetrics, ScrollState};

    use super::*;
    use crate::app_components::VIEW_LAYOUT;

    const IDS: [(NodeId, TuiMouseTarget); 2] = [
        (CONTENT_PANE_ID, TuiMouseTarget::Transcript),
        (DIRECTORY_ID, TuiMouseTarget::Directory),
    ];

    /// An area of four columns and this many rows. It is empty, so it has no width of its own.
    fn area(id: NodeId, rows: u16) -> Node {
        Node::scroll(&ScrollState::new(), Node::column(Vec::new()))
            .width(Size::Fixed(4))
            .height(Size::Fixed(rows))
            .id(id)
    }

    /// The map of `node` on ten columns and ten rows.
    fn map(node: Node) -> TuiMouseMap {
        let root = Node::column(vec![node]);
        let tree = layout_with(&root, Rect::from_size(10, 10), VIEW_LAYOUT);
        TuiMouseMap::of(&tree, &IDS)
    }

    // THE TREES OF THESE TWO TESTS: a stack hands each child its own whole rectangle, so the upper
    // area stands in a column of its own; and a node with a flexible width grows downwards in a
    // column that has free rows (`grows`, crates/zc-term/src/layout.rs), so every node here that
    // must keep its rows has a fixed width too. Corrected by the coordinator, who found both causes
    // by printing the laid-out trees.
    #[test]
    fn the_upper_of_two_areas_is_found_and_none_outside() {
        let (lower, upper) = (area(CONTENT_PANE_ID, 5), area(DIRECTORY_ID, 2));
        let upper = Node::column(vec![upper]);
        let both = Node::stack(vec![lower, upper])
            .width(Size::Fixed(4))
            .height(Size::Fixed(5));
        let map = map(both);
        assert!(map.at(0, 4) == Some(TuiMouseTarget::Transcript), "alone");
        assert!(map.at(0, 1) == Some(TuiMouseTarget::Directory), "the upper");
        assert!(map.at(0, 5).is_none(), "outside");
    }

    #[test]
    fn an_area_that_is_cut_is_found_only_where_it_shows() {
        let (gone, cut) = (area(DIRECTORY_ID, 2), area(CONTENT_PANE_ID, 5));
        let mut scroll = ScrollState::new();
        scroll.apply_metrics(ScrollMetrics {
            content_height: 7,
            viewport_height: 3,
            offset: 0,
        });
        assert!(scroll.scroll_by(2), "the first area is scrolled out");
        let around = Node::scroll(&scroll, Node::column(vec![gone, cut]))
            .width(Size::Fixed(4))
            .height(Size::Fixed(3));
        let map = map(around);
        for row in 0..3 {
            let found = map.at(0, row);
            assert!(found == Some(TuiMouseTarget::Transcript), "row {row}");
        }
        assert!(map.at(0, 3).is_none(), "behind the edge that cuts it");
    }
}
