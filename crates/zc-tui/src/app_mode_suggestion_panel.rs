//! Port of `apps/zcode-cli/packages/tui/src/app-mode-suggestion-panel.tsx`: the panel with the
//! modes that match the `/mode` command being typed.
//!
//! Differences: the component is in two parts, a [`ModeSuggestionPanelView`] and its element tree
//! ([`mode_suggestion_panel_node`]); what every such box has in common is said in
//! `app_effort_suggestion_panel`. Between the label and the detail stand the free columns, at
//! least two.

use zc_term::node::Node;

use crate::app_components::{cells, panel_node, text_node, unshrunk};
use crate::app_effort_suggestion_panel::{detail_row_node, empty_row_node};
use crate::app_input::{VisibleWindow, clamp_index};
use crate::app_terminal_width::{display_width, truncate_display};
use crate::theme::PaletteColor;
use crate::types::TuiModeOption;

const MODE_OPTION_VISIBLE_COUNT: i64 = 3;
const MODE_OPTION_PANEL_CHROME_ROWS: usize = 2;
const MODE_OPTION_ROW_HEIGHT: usize = 1;
/// `MODE_ROW_SELECTOR_WIDTH`: `> ` or two spaces.
pub const MODE_ROW_SELECTOR_WIDTH: usize = 2;
/// `MODE_ROW_DETAIL_GAP_WIDTH`: the least room between the label and the detail.
pub const MODE_ROW_DETAIL_GAP_WIDTH: usize = 2;
const MODE_ROW_MIN_CONTENT_WIDTH: f64 = 12.0;
const MODE_ROW_MIN_LABEL_WIDTH: usize = 6;
const MODE_ROW_FALLBACK_CONTENT_WIDTH: usize = 80;
const MODE_ROW_MAX_DETAIL_RATIO: f64 = 0.65;

/// `FittedModeOptionRow`: a row's texts cut to the content width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FittedModeOptionRow {
    /// What the mode does (empty: none, and no gap).
    pub detail: String,
    /// Its display width.
    pub detail_width: usize,
    /// The label.
    pub label: String,
}

/// `ModeSuggestionRow`: the selector (accent when selected, else muted), the label (accent when
/// selected, else text), the detail at the right edge (muted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeSuggestionRow {
    /// The texts.
    pub fitted: FittedModeOptionRow,
    /// The row is the highlighted one.
    pub selected: bool,
}

impl ModeSuggestionRow {
    /// The text before the label.
    pub fn selector(&self) -> &'static str {
        if self.selected { "> " } else { "  " }
    }

    /// The selector's colour.
    pub fn selector_fg(&self) -> PaletteColor {
        if self.selected {
            PaletteColor::Accent
        } else {
            PaletteColor::Muted
        }
    }

    /// The label's colour.
    pub fn label_fg(&self) -> PaletteColor {
        if self.selected {
            PaletteColor::Accent
        } else {
            PaletteColor::Text
        }
    }
}

/// What the panel draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeSuggestionPanelView {
    /// The title in the top border.
    pub title: &'static str,
    /// The box's height, its border included.
    pub height: usize,
    /// The rows, top to bottom.
    pub rows: Vec<ModeSuggestionRow>,
    /// The text in their place when there is none (in `warning`).
    pub empty: Option<&'static str>,
}

/// `ModeSuggestionPanel` in a box whose content is `content_width` columns wide (none: 80).
pub fn mode_suggestion_panel(
    content_width: Option<f64>,
    current_mode: &str,
    modes: &[TuiModeOption],
    selected_index: i64,
) -> ModeSuggestionPanelView {
    let visible = visible_mode_option_window(modes, selected_index, MODE_OPTION_VISIBLE_COUNT);
    let row_content_width = normalize_mode_row_content_width(content_width);
    let rows: Vec<ModeSuggestionRow> = visible
        .items
        .iter()
        .enumerate()
        .map(|(index, mode)| ModeSuggestionRow {
            fitted: fit_mode_option_row(
                &mode_detail(mode, mode.id.as_str() == current_mode),
                &mode.label,
                row_content_width,
            ),
            selected: index == visible.selected_index,
        })
        .collect();
    ModeSuggestionPanelView {
        title: "Modes",
        height: MODE_OPTION_PANEL_CHROME_ROWS + rows.len().max(1) * MODE_OPTION_ROW_HEIGHT,
        empty: rows.is_empty().then_some("No matching modes."),
        rows,
    }
}

/// The element tree of the panel, with the free row under it.
pub fn mode_suggestion_panel_node(view: &ModeSuggestionPanelView) -> Node {
    let rows = view.rows.iter().map(|row| {
        detail_row_node(
            text_node(row.selector(), row.selector_fg()).w(cells(MODE_ROW_SELECTOR_WIDTH)),
            unshrunk(&row.fitted.label, row.label_fg()),
            &row.fitted.detail,
            MODE_ROW_DETAIL_GAP_WIDTH,
        )
    });
    let rows = rows.chain(view.empty.map(empty_row_node)).collect();
    panel_node(view.title, PaletteColor::Border, view.height, 0, rows)
}

/// `visibleModeOptionWindow`: at most `max_visible` modes, the selected one among them.
pub fn visible_mode_option_window(
    modes: &[TuiModeOption],
    selected_index: i64,
    max_visible: i64,
) -> VisibleWindow<TuiModeOption> {
    if modes.is_empty() || max_visible <= 0 {
        return VisibleWindow {
            items: Vec::new(),
            selected_index: 0,
            start_index: 0,
        };
    }
    let clamped = clamp_index(selected_index, modes.len());
    let visible_count = usize::try_from(max_visible)
        .unwrap_or(usize::MAX)
        .min(modes.len());
    let start_index = (clamped + 1)
        .saturating_sub(visible_count)
        .min(modes.len() - visible_count);
    VisibleWindow {
        items: modes[start_index..start_index + visible_count].to_vec(),
        selected_index: clamped - start_index,
        start_index,
    }
}

fn mode_detail(mode: &TuiModeOption, current: bool) -> String {
    if current {
        format!("{}  current", mode.description)
    } else {
        mode.description.to_string()
    }
}

fn fit_mode_option_row(detail: &str, label: &str, content_width: usize) -> FittedModeOptionRow {
    let detail = truncate_display(detail, detail_column_budget(detail, content_width));
    let detail_width = display_width(&detail);
    let detail_gap_width = if detail.is_empty() {
        0
    } else {
        MODE_ROW_DETAIL_GAP_WIDTH
    };
    let label_budget = content_width
        .saturating_sub(MODE_ROW_SELECTOR_WIDTH + detail_gap_width + detail_width)
        .max(1);
    FittedModeOptionRow {
        detail,
        detail_width,
        label: truncate_display(label, label_budget),
    }
}

fn detail_column_budget(detail: &str, content_width: usize) -> usize {
    if detail.is_empty() {
        return 0;
    }
    let detail_max = (content_width as f64 * MODE_ROW_MAX_DETAIL_RATIO).floor() as usize;
    detail_max.min(content_width.saturating_sub(
        MODE_ROW_SELECTOR_WIDTH + MODE_ROW_DETAIL_GAP_WIDTH + MODE_ROW_MIN_LABEL_WIDTH,
    ))
}

fn normalize_mode_row_content_width(content_width: Option<f64>) -> usize {
    match content_width {
        Some(width) if width.is_finite() => width.floor().max(MODE_ROW_MIN_CONTENT_WIDTH) as usize,
        _ => MODE_ROW_FALLBACK_CONTENT_WIDTH,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_components::tests::drawn_trees;
    use crate::app_effort_command::tests::components_record;
    use crate::app_file_mention_panel::tests::panel_box;
    use crate::app_mode_command::filter_mode_options;
    use crate::app_model_suggestion_panel::tests::{empty_row, recorded_width, suggestion_row_box};

    fn row_tree(row: &ModeSuggestionRow) -> Value {
        let text = |fg: PaletteColor, width: usize, text: &str| {
            let style = json!({"fg": fg.hex(), "flexShrink": 0, "width": width});
            json!(["text", {"style": style}, [text]])
        };
        let label = &row.fitted.label;
        let mut cells = vec![
            text(row.selector_fg(), MODE_ROW_SELECTOR_WIDTH, row.selector()),
            text(row.label_fg(), display_width(label), label),
        ];
        if !row.fitted.detail.is_empty() {
            let gap = json!({"flexGrow": 1, "minWidth": MODE_ROW_DETAIL_GAP_WIDTH});
            cells.push(json!(["box", {"style": gap}, []]));
            let (width, detail) = (row.fitted.detail_width, &row.fitted.detail);
            cells.push(text(PaletteColor::Muted, width, detail));
        }
        suggestion_row_box(&cells)
    }

    fn ids(modes: &[TuiModeOption]) -> Vec<&'static str> {
        modes.iter().map(|mode| mode.id.as_str()).collect()
    }

    fn recorded_view(row: &Value) -> ModeSuggestionPanelView {
        let mut modes = filter_mode_options("/mode");
        modes.truncate(row["count"].as_u64().unwrap() as usize);
        assert_eq!(json!(ids(&modes)), row["ids"]);
        mode_suggestion_panel(
            recorded_width(&row["contentWidth"]),
            row["currentMode"].as_str().unwrap(),
            &modes,
            row["selectedIndex"].as_i64().unwrap(),
        )
    }

    #[test]
    fn the_panel_is_drawn_as_recorded() {
        let draw = |row: &Value| Some(mode_suggestion_panel_node(&recorded_view(row)));
        assert_eq!(drawn_trees("modePanel", draw), 192);
    }

    #[test]
    fn the_panel_draws_the_recorded_tree() {
        let rows = components_record("modePanel");
        assert_eq!(rows.len(), 192);
        for row in rows {
            let view = recorded_view(&row);
            let mut trees: Vec<Value> = view.rows.iter().map(row_tree).collect();
            trees.extend(view.empty.map(empty_row));
            let tree = panel_box(view.title, view.height, &trees);
            assert_eq!(tree, row["tree"], "{} {}", row["ids"], row["contentWidth"]);
        }
    }

    #[test]
    fn the_window_is_the_recorded_one() {
        let rows = components_record("modeWindow");
        assert_eq!(rows.len(), 9);
        for row in rows {
            let mut modes = filter_mode_options("/mode");
            modes.truncate(row["length"].as_u64().unwrap() as usize);
            let number = |name: &str| row[name].as_i64().unwrap();
            let found =
                visible_mode_option_window(&modes, number("selectedIndex"), number("maxVisible"));
            let answer = json!([ids(&found.items), found.selected_index, found.start_index]);
            assert_eq!(answer, row["answer"], "{row}");
        }
    }
}
