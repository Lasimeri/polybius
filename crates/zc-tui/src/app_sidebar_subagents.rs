//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-subagents.tsx`: the subagents section of
//! the sidebar: the running ones, the fold of the ended ones, the ended ones while it is open.
//!
//! The React component becomes [`SubagentsSectionView`]: the section's header and, while it is
//! expanded, the rows of its scroll box with their colours and what a click on each does. The
//! component's own state (whether the ended ones are shown) and the terminal's height are
//! parameters.

use zc_i18n::types::TuiCopy;
use zc_shared::zcode_protocol::index::ZCodeSessionEndedSubagentStatus;

use crate::app_sidebar_layout::SIDEBAR_CONTENT_WIDTH;
use crate::app_sidebar_section_header::{SidebarSectionHeader, sidebar_section_header};
use crate::app_subagent_view::subagent_status_label;
use crate::app_subagents::{SubagentItem, Subagents};
use crate::app_terminal_width::truncate_display;
use crate::theme::PaletteColor;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_subagents::{SubagentRead, SubagentsOptions};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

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
            let view = subagents_section(
                &controller,
                default_tui_copy(),
                case["expanded"] == true,
                case["endedOpen"] == true,
                case["terminalHeight"].as_u64().unwrap() as usize,
            );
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
