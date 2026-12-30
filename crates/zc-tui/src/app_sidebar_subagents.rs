//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-subagents.tsx`: the subagents section of
//! the sidebar: the running ones, the fold of the ended ones, the ended ones while it is open.
//!
//! The React component becomes [`SubagentsSectionView`]: the section's header and, while it is
//! expanded, the rows of its scroll box with their colours and what a click on each does. The
//! component's own state (whether the ended ones are shown) and the terminal's height are
//! parameters.

use zc_i18n::types::TuiCopy;
use zc_shared::zcode_protocol::index::ZCodeSessionEndedSubagentStatus;
use zc_term::node::Node;
use zc_term::widgets::scroll::ScrollState;
use zc_term::wrap::WrapMode;

use crate::app_components::{cells, text_node};
use crate::app_sidebar_layout::SIDEBAR_CONTENT_WIDTH;
use crate::app_sidebar_section_header::{
    SidebarSectionHeader, section_node, sidebar_section_header,
};
use crate::app_subagent_view::subagent_status_label;
use crate::app_subagents::{SubagentItem, Subagents};
use crate::app_terminal_width::truncate_display;
use crate::app_transcript_components::SCROLL_BAR_COLORS;
use crate::theme::PaletteColor;
use crate::theme::legacy_palette::{background, foreground};

/// The rows of the screen the section leaves to the rest of the sidebar.
const OTHER_SIDEBAR_ROWS: usize = 22;
const MIN_LIST_ROWS: usize = 3;

/// What a click on a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentsSectionClick {
    /// `onOpen(item)`.
    Open(SubagentItem),
    /// Shows or hides the ended ones.
    ToggleEnded,
    /// `controller.loadMore()`.
    LoadMore,
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentsSectionRow {
    /// The text.
    pub text: String,
    /// The colour.
    pub fg: PaletteColor,
    /// The background of an item's two rows.
    pub background: Option<PaletteColor>,
    /// The click.
    pub click: Option<SubagentsSectionClick>,
}

/// The scroll box of an expanded section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentsSectionList {
    /// Its height in rows.
    pub height: usize,
    /// Its rows.
    pub rows: Vec<SubagentsSectionRow>,
}

/// The section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentsSectionView {
    /// The header; a click on it folds the section.
    pub header: SidebarSectionHeader,
    /// The list, `None` while the section is folded.
    pub list: Option<SubagentsSectionList>,
}

/// `SubagentsSection`.
pub fn subagents_section(
    controller: &Subagents,
    copy: &TuiCopy,
    expanded: bool,
    ended_open: bool,
    terminal_height: usize,
) -> SubagentsSectionView {
    let directory = controller.directory();
    let labels = &copy.sidebar.subagents;
    let header = sidebar_section_header(
        &format!("{} ({})", labels.title, directory.running.len()),
        expanded,
    );
    if !expanded {
        return SubagentsSectionView { header, list: None };
    }
    let selected = controller.selected();
    let running = directory.running.iter().cloned().map(SubagentItem::Running);
    let ended = directory
        .ended
        .items
        .iter()
        .filter(|_| ended_open)
        .cloned()
        .map(SubagentItem::Ended);
    let mut rows = Vec::new();
    for item in running.chain(ended) {
        let is_selected = selected
            .as_ref()
            .is_some_and(|selected| selected.child_session_id() == item.child_session_id());
        let failed = matches!(&item, SubagentItem::Ended(item)
            if item.status == ZCodeSessionEndedSubagentStatus::Failed);
        let background = Some(if is_selected {
            PaletteColor::Panel
        } else {
            PaletteColor::PanelAlt
        });
        let name = format!(
            "{} {}",
            if is_selected { "\u{203a}" } else { "\u{b7}" },
            item.title()
        );
        let state = format!(
            "  {} \u{b7} {}",
            item.subagent_type(),
            subagent_status_label(&item, labels)
        );
        let click = Some(SubagentsSectionClick::Open(item));
        rows.push(SubagentsSectionRow {
            text: truncate_display(&name, SIDEBAR_CONTENT_WIDTH - 1),
            fg: if is_selected {
                PaletteColor::Accent
            } else {
                PaletteColor::Text
            },
            background,
            click: click.clone(),
        });
        rows.push(SubagentsSectionRow {
            text: truncate_display(&state, SIDEBAR_CONTENT_WIDTH - 1),
            fg: if failed {
                PaletteColor::Danger
            } else {
                PaletteColor::Muted
            },
            background,
            click,
        });
    }
    if directory.ended.total > 0 {
        rows.push(SubagentsSectionRow {
            text: format!(
                "{} {}",
                if ended_open { "\u{25bc}" } else { "\u{25b6}" },
                (labels.ended)(i64::try_from(directory.ended.total).unwrap_or(i64::MAX))
            ),
            fg: PaletteColor::Muted,
            background: None,
            click: Some(SubagentsSectionClick::ToggleEnded),
        });
    }
    if ended_open && directory.ended.next_cursor.is_some() {
        rows.push(SubagentsSectionRow {
            text: labels.more.to_string(),
            fg: PaletteColor::Accent,
            background: None,
            click: Some(SubagentsSectionClick::LoadMore),
        });
    }
    let content_height = rows.len();
    if content_height == 0 {
        rows.push(SubagentsSectionRow {
            text: if controller.directory_error().is_some() {
                labels.unavailable
            } else {
                labels.empty
            }
            .to_string(),
            fg: PaletteColor::Muted,
            background: None,
            click: None,
        });
    }
    let most = terminal_height
        .saturating_sub(OTHER_SIDEBAR_ROWS)
        .max(MIN_LIST_ROWS);
    SubagentsSectionView {
        header,
        list: Some(SubagentsSectionList {
            height: content_height.max(1).min(most),
            rows,
        }),
    }
}

/// The element tree of the section. The host keeps `scroll` for the list as long as the section is
/// unfolded. The bar has no arrows here, unlike the transcript's.
pub fn subagents_section_node(view: &SubagentsSectionView, scroll: &ScrollState) -> Node {
    let list = view.list.as_ref().map(|list| {
        // The two rows of an item share its background.
        let items = list
            .rows
            .chunk_by(|one, next| one.click.is_some() && one.click == next.click);
        let items = items.flat_map(|rows| {
            let texts = rows.iter().map(|row| text_node(&row.text, row.fg).h(1));
            match rows[0].background {
                Some(color) => {
                    let texts = texts.map(|text| text.wrap(WrapMode::NoWrap)).collect();
                    let item = Node::column(texts).h(cells(rows.len()));
                    vec![item.fill(background(color.hex()))]
                }
                None => texts.collect(),
            }
        });
        let (track, thumb) = SCROLL_BAR_COLORS;
        Node::scroll(scroll, Node::column(items.collect()))
            .id(crate::renderer_mouse::DIRECTORY_ID)
            .scrollbar(background(track), foreground(thumb))
            .bar_without_arrows()
            .h(cells(list.height))
    });
    section_node(&view.header, list.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_startup::tests::{screen_rows, unequal_rows};
    use crate::app_subagents::{SubagentRead, SubagentsOptions};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    /// The section of a recorded case.
    fn recorded_section(case: &Value) -> SubagentsSectionView {
        let directory = case["directory"].clone();
        let reads: Arc<Mutex<Vec<SubagentRead>>> = Arc::default();
        let mut controller = Subagents::new(
            SubagentsOptions {
                get_main_session_id: Arc::new(|| None),
                read_subagents: Some(Arc::new(move |_| {
                    serde_json::from_value(directory.clone()).map_err(|_| "no".to_string())
                })),
                read_subagent_transcript: None,
                workspace_directory: None,
            },
            {
                let reads = reads.clone();
                Arc::new(move |read| reads.lock().unwrap().push(read))
            },
        );
        controller.sync_main_session();
        let read = reads.lock().unwrap().remove(0);
        let result = read();
        controller.settle(result);
        if let Some(item) = case["selected"].as_object() {
            let item = serde_json::from_value(Value::Object(item.clone())).unwrap();
            controller.open(SubagentItem::Running(item));
        }
        subagents_section(
            &controller,
            default_tui_copy(),
            case["expanded"] == true,
            case["endedOpen"] == true,
            case["terminalHeight"].as_u64().unwrap() as usize,
        )
    }

    /// Every row of the `section` lines of lanes/t18/sidebar_frames_probe.out, the list at its
    /// top. Two rows of "ended open, 28 rows" differ, in the thumb of the bar alone: the original
    /// takes its length from what the box showed before the ended ones were unfolded.
    #[test]
    fn the_section_is_drawn_as_recorded() {
        let (mut seen, mut bars, mut other) = (0, 0, Vec::new());
        // A row without the bar at its end.
        let bare = |row: &str| {
            let bar = [
                '\u{2580}', '\u{2584}', '\u{2588}', '\u{25b2}', '\u{25bc}', ' ',
            ];
            row.trim_end_matches(bar).to_string()
        };
        for line in include_str!("../../../lanes/t18/sidebar_frames_probe.out").lines() {
            let Some(line) = line.strip_prefix("section\t") else {
                continue;
            };
            seen += 1;
            let case: Value = serde_json::from_str(line).unwrap();
            let view = recorded_section(&case);
            let node = subagents_section_node(&view, &ScrollState::new());
            let height = u16::try_from(case["terminalHeight"].as_u64().unwrap()).unwrap();
            let screen = Node::column(vec![node]);
            let found = screen_rows(&screen, cells(SIDEBAR_CONTENT_WIDTH), height);
            let recorded = case["rows"].as_array().unwrap().iter();
            let recorded: Vec<String> = recorded.map(|row| bare(row.as_str().unwrap())).collect();
            let without: Vec<String> = found.iter().map(|row| bare(row)).collect();
            let unequal = unequal_rows(&without, &json!(recorded));
            bars += unequal_rows(&found, &case["rows"]).len() - unequal.len();
            for row in unequal {
                other.push(format!("{} {row}", case["label"]));
            }
        }
        assert_eq!((seen, bars), (8, 2));
        assert_eq!(other.len(), 0, "{}", other.join("\n"));
    }

    /// The `section` lines of lanes/t18/subagent_view_probe.out: the directory (or its error),
    /// the selected item, the fold and the terminal's height, and the rows the original
    /// renders.
    #[test]
    fn the_section_is_the_originals() {
        let mut seen = 0;
        for line in include_str!("../../../lanes/t18/subagent_view_probe.out").lines() {
            let Some(line) = line.strip_prefix("section\t") else {
                continue;
            };
            seen += 1;
            let case: Value = serde_json::from_str(line).unwrap();
            let view = recorded_section(&case);
            let mut rows = vec![json!([view.header.text, view.header.fg.hex(), true, null])];
            for row in view.list.iter().flat_map(|list| &list.rows) {
                rows.push(json!([
                    row.text,
                    row.fg.hex(),
                    row.click.is_some(),
                    row.background.map(PaletteColor::hex)
                ]));
            }
            assert_eq!(
                json!({"rows": rows, "height": view.list.map(|list| list.height)}),
                case["output"],
                "{}",
                case["label"]
            );
        }
        assert_eq!(seen, 8, "the probe's cases");
    }
}
