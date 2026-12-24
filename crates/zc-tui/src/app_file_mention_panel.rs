//! Port of `apps/zcode-cli/packages/tui/src/app-file-mention-panel.tsx`: the panel with the paths
//! that match the `@` mention being typed.
//!
//! Differences: the element tree is a [`FileMentionPanelView`]; what every such box has in common
//! (background `panel`, a border in `border`, one column of padding left and right, an empty row
//! below, the full width) is said here and drawn by `panel_node` of `app_components`;
//! [`file_mention_panel_node`] is the tree. The rows wrap by words.

use zc_i18n::types::{TuiCopy, TuiFileMentionRowInput};
use zc_term::node::Node;

use crate::app_components::{cells, panel_node, text_node};
use crate::app_file_mentions::{
    FILE_MENTION_VISIBLE_COUNT, FileMentionState, visible_file_mention_window,
};
use crate::app_terminal_width::word_wrapped_line_count;
use crate::theme::legacy_palette::PaletteColor;

const FILE_MENTION_PANEL_CHROME_ROWS: usize = 2;
const FILE_MENTION_FALLBACK_CONTENT_WIDTH: f64 = 80.0;
const MIN_FILE_MENTION_CONTENT_WIDTH: f64 = 8.0;

/// A row of the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMentionPanelRow {
    /// The element's key: the path, or the row's place.
    pub key: String,
    /// The colour.
    pub fg: PaletteColor,
    /// The rows of the terminal it takes, wrapped by words.
    pub height: usize,
    /// The text.
    pub text: String,
}

/// What the panel draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMentionPanelView {
    /// The title in the top border.
    pub title: &'static str,
    /// The box's height, its border included.
    pub height: usize,
    /// The rows, top to bottom.
    pub rows: Vec<FileMentionPanelRow>,
}

/// `FileMentionPanel` in a box whose content is `content_width` columns wide (none: 80).
pub fn file_mention_panel(
    content_width: Option<f64>,
    copy: &TuiCopy,
    state: &FileMentionState,
) -> FileMentionPanelView {
    let row_content_width = normalize_file_mention_content_width(content_width);
    let visible = visible_file_mention_window(
        &state.items,
        state.selected_index as i64,
        FILE_MENTION_VISIBLE_COUNT as i64,
    );
    let rows: Vec<FileMentionPanelRow> = if visible.items.is_empty() {
        let text = if state.loading {
            copy.file_mention.loading
        } else {
            copy.file_mention.empty
        };
        vec![FileMentionPanelRow {
            key: "file-mention-0".to_string(),
            fg: PaletteColor::Warning,
            height: 1,
            text: text.to_string(),
        }]
    } else {
        visible
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let selected = index == visible.selected_index;
                let text = (copy.file_mention.row)(&TuiFileMentionRowInput {
                    path: &item.path,
                    selected,
                });
                FileMentionPanelRow {
                    key: item.path.clone(),
                    fg: if selected {
                        PaletteColor::Accent
                    } else {
                        PaletteColor::Text
                    },
                    height: word_wrapped_line_count(&text, row_content_width),
                    text,
                }
            })
            .collect()
    };
    FileMentionPanelView {
        title: copy.file_mention.title,
        height: FILE_MENTION_PANEL_CHROME_ROWS + rows.iter().map(|row| row.height).sum::<usize>(),
        rows,
    }
}

fn normalize_file_mention_content_width(content_width: Option<f64>) -> f64 {
    match content_width {
        Some(width) if width.is_finite() => width.floor().max(MIN_FILE_MENTION_CONTENT_WIDTH),
        _ => FILE_MENTION_FALLBACK_CONTENT_WIDTH,
    }
}

/// The element tree of the panel, with the free row under it.
pub fn file_mention_panel_node(view: &FileMentionPanelView) -> Node {
    let rows = view.rows.iter();
    let rows = rows.map(|row| text_node(&row.text, row.fg).h(cells(row.height)));
    panel_node(
        view.title,
        PaletteColor::Border,
        view.height,
        0,
        rows.collect(),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_components::tests::drawn_trees;
    use crate::app_effort_command::tests::components_record;
    use crate::app_file_mentions::ActiveFileMention;
    use crate::app_locale::default_tui_copy;

    /// The box every suggestion panel draws around its rows, as the record writes it.
    pub(crate) fn panel_box(title: &str, height: usize, rows: &[Value]) -> Value {
        let style = json!({
            "backgroundColor": PaletteColor::Panel.hex(),
            "border": true,
            "borderColor": PaletteColor::Border.hex(),
            "flexDirection": "column",
            "height": height,
            "marginBottom": 1,
            "paddingLeft": 1,
            "paddingRight": 1,
            "width": "100%"
        });
        json!([["box", {"title": title, "style": style}, rows]])
    }

    fn recorded_view(row: &Value) -> FileMentionPanelView {
        let path = |index: u64| {
            let kind = if index.is_multiple_of(3) {
                "directory"
            } else {
                "file"
            };
            let long = "a/long/path with blanks/that wraps in a narrow panel/file.ts";
            let path = if index == 1 {
                long.to_string()
            } else {
                format!("p{index}")
            };
            serde_json::from_value(json!({"kind": kind, "path": path})).unwrap()
        };
        let state = FileMentionState {
            mention: ActiveFileMention {
                end_offset: 1,
                token: String::new(),
                trigger_index: 0,
            },
            error: None,
            items: (0..row["count"].as_u64().unwrap()).map(path).collect(),
            loading: row["loading"].as_bool().unwrap(),
            selected_index: row["selectedIndex"].as_u64().unwrap() as usize,
            truncated: false,
        };
        file_mention_panel(row["contentWidth"].as_f64(), default_tui_copy(), &state)
    }

    #[test]
    fn the_panel_is_drawn_as_recorded() {
        let draw = |row: &Value| Some(file_mention_panel_node(&recorded_view(row)));
        assert_eq!(drawn_trees("mentionPanel", draw), 16);
    }

    #[test]
    fn the_panel_draws_the_recorded_tree() {
        let rows = components_record("mentionPanel");
        assert_eq!(rows.len(), 16);
        for row in rows {
            let view = recorded_view(&row);
            let texts: Vec<Value> = view
                .rows
                .iter()
                .map(|one| {
                    let style = json!({
                        "fg": one.fg.hex(),
                        "height": one.height,
                        "width": "100%",
                        "wrapMode": "word"
                    });
                    json!(["text", {"style": style}, [one.text]])
                })
                .collect();
            assert_eq!(panel_box(view.title, view.height, &texts), row["tree"]);
        }
    }
}
