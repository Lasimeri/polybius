//! Port of `apps/zcode-cli/packages/tui/src/app-effort-suggestion-panel.tsx`: the panel with the
//! efforts that match the `/effort` command being typed.
//!
//! Differences: the element tree is an [`EffortSuggestionPanelView`]; what every such box has in
//! common (background `panel`, a border in `border`, one column of padding left and right, an
//! empty row below, the full width) is said here and drawn by `panel_node` of `app_components`;
//! [`effort_suggestion_panel_node`] is the tree. Between the label and the detail stand the free
//! columns, at least two.

use zc_json::number::is_js_whitespace;
use zc_term::node::{Align, Node};

use crate::app_components::{cells, panel_node, text_node, unshrunk};
use crate::app_input::visible_effort_option_window;
use crate::app_terminal_width::{display_width, truncate_display};
use crate::theme::legacy_palette::PaletteColor;
use crate::types::TuiEffortOption;

const EFFORT_OPTION_VISIBLE_COUNT: i64 = 6;
const EFFORT_OPTION_PANEL_CHROME_ROWS: usize = 2;
const EFFORT_OPTION_ROW_HEIGHT: usize = 1;
/// `EFFORT_ROW_SELECTOR_WIDTH`: `> ` or two spaces.
pub const EFFORT_ROW_SELECTOR_WIDTH: usize = 2;
/// `EFFORT_ROW_DETAIL_GAP_WIDTH`: the least room between the label and the detail.
pub const EFFORT_ROW_DETAIL_GAP_WIDTH: usize = 2;
const EFFORT_ROW_MIN_CONTENT_WIDTH: f64 = 12.0;
const EFFORT_ROW_MIN_LABEL_WIDTH: usize = 4;
const EFFORT_ROW_FALLBACK_CONTENT_WIDTH: usize = 80;
const EFFORT_ROW_MAX_DETAIL_RATIO: f64 = 0.65;

/// `FittedEffortOptionRow`: a row's texts cut to the content width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FittedEffortOptionRow {
    /// The detail (empty: none, and no gap).
    pub detail: String,
    /// Its display width.
    pub detail_width: usize,
    /// The label.
    pub label: String,
}

/// `EffortSuggestionRow`: the selector (accent when selected, else muted), the label (accent when
/// selected, else text), the detail at the right edge (muted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortSuggestionRow {
    /// The element's key: the effort's id.
    pub key: String,
    /// The texts.
    pub fitted: FittedEffortOptionRow,
    /// The row is the highlighted one.
    pub selected: bool,
}

impl EffortSuggestionRow {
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
pub struct EffortSuggestionPanelView {
    /// The title in the top border.
    pub title: &'static str,
    /// The box's height, its border included.
    pub height: usize,
    /// The rows, top to bottom.
    pub rows: Vec<EffortSuggestionRow>,
    /// The text in their place when there is none (in `warning`).
    pub empty: Option<&'static str>,
}

/// `EffortSuggestionPanel` in a box whose content is `content_width` columns wide (none: 80).
pub fn effort_suggestion_panel(
    content_width: Option<f64>,
    current_effort: &str,
    efforts: &[TuiEffortOption],
    selected_index: i64,
) -> EffortSuggestionPanelView {
    let visible =
        visible_effort_option_window(efforts, selected_index, EFFORT_OPTION_VISIBLE_COUNT);
    let row_content_width = normalize_effort_row_content_width(content_width);
    let rows: Vec<EffortSuggestionRow> = visible
        .items
        .iter()
        .enumerate()
        .map(|(index, effort)| EffortSuggestionRow {
            key: effort.id.clone(),
            fitted: fit_effort_option_row(
                &effort_detail(effort, effort.id == current_effort),
                &effort.label,
                row_content_width,
            ),
            selected: index == visible.selected_index,
        })
        .collect();
    EffortSuggestionPanelView {
        title: "Effort",
        height: EFFORT_OPTION_PANEL_CHROME_ROWS + rows.len().max(1) * EFFORT_OPTION_ROW_HEIGHT,
        empty: rows.is_empty().then_some("No matching efforts."),
        rows,
    }
}

/// The element tree of the panel, with the free row under it.
pub fn effort_suggestion_panel_node(view: &EffortSuggestionPanelView) -> Node {
    let rows = view.rows.iter().map(|row| {
        detail_row_node(
            text_node(row.selector(), row.selector_fg()).w(cells(EFFORT_ROW_SELECTOR_WIDTH)),
            unshrunk(&row.fitted.label, row.label_fg()),
            &row.fitted.detail,
            EFFORT_ROW_DETAIL_GAP_WIDTH,
        )
    });
    let rows = rows.chain(view.empty.map(empty_row_node)).collect();
    panel_node(view.title, PaletteColor::Border, view.height, 0, rows)
}

/// A row of a panel: the selector, the label and, at the right edge, the muted `detail` after
/// `gap` free columns at least.
pub(crate) fn detail_row_node(selector: Node, label: Node, detail: &str, gap: usize) -> Node {
    let mut row = vec![selector, label];
    if !detail.is_empty() {
        row.push(Node::column(Vec::new()).flex(1).min_width(cells(gap)));
        row.push(unshrunk(detail, PaletteColor::Muted));
    }
    Node::row(row).align(Align::Center).h(1)
}

/// The text in a panel without rows.
pub(crate) fn empty_row_node(text: &str) -> Node {
    text_node(text, PaletteColor::Warning).h(1)
}

fn effort_detail(effort: &TuiEffortOption, current: bool) -> String {
    let description = effort.description.as_deref().unwrap_or_default();
    let alias = if effort.label != effort.id {
        effort.id.as_str()
    } else {
        ""
    };
    let parts = [
        description.trim_matches(is_js_whitespace),
        alias,
        if current { "current" } else { "" },
    ];
    let shown: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    shown.join("  ")
}

fn fit_effort_option_row(detail: &str, label: &str, content_width: usize) -> FittedEffortOptionRow {
    let detail = truncate_display(detail, detail_column_budget(detail, content_width));
    let detail_width = display_width(&detail);
    let detail_gap_width = if detail.is_empty() {
        0
    } else {
        EFFORT_ROW_DETAIL_GAP_WIDTH
    };
    let label_budget = content_width
        .saturating_sub(EFFORT_ROW_SELECTOR_WIDTH + detail_gap_width + detail_width)
        .max(1);
    FittedEffortOptionRow {
        detail,
        detail_width,
        label: truncate_display(label, label_budget),
    }
}

fn detail_column_budget(detail: &str, content_width: usize) -> usize {
    if detail.is_empty() {
        return 0;
    }
    let detail_max = (content_width as f64 * EFFORT_ROW_MAX_DETAIL_RATIO).floor() as usize;
    let detail_budget = content_width.saturating_sub(
        EFFORT_ROW_SELECTOR_WIDTH + EFFORT_ROW_DETAIL_GAP_WIDTH + EFFORT_ROW_MIN_LABEL_WIDTH,
    );
    detail_max.min(detail_budget)
}

fn normalize_effort_row_content_width(content_width: Option<f64>) -> usize {
    match content_width {
        Some(width) if width != 0.0 && width.is_finite() => {
            width.floor().max(EFFORT_ROW_MIN_CONTENT_WIDTH) as usize
        }
        _ => EFFORT_ROW_FALLBACK_CONTENT_WIDTH,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_components::tests::drawn_trees;
    use crate::app_effort_command::tests::components_record;
    use crate::app_file_mention_panel::tests::panel_box;

    fn row_tree(row: &EffortSuggestionRow) -> Value {
        let text = |fg: PaletteColor, width: usize, text: &str| json!(["text", {"style": {"fg": fg.hex(), "flexShrink": 0, "width": width}}, [text]]);
        let label_width = display_width(&row.fitted.label);
        let mut cells = vec![
            text(row.selector_fg(), EFFORT_ROW_SELECTOR_WIDTH, row.selector()),
            text(row.label_fg(), label_width, &row.fitted.label),
        ];
        if !row.fitted.detail.is_empty() {
            let gap = json!({"flexGrow": 1, "minWidth": EFFORT_ROW_DETAIL_GAP_WIDTH});
            cells.push(json!(["box", {"style": gap}, []]));
            cells.push(text(
                PaletteColor::Muted,
                row.fitted.detail_width,
                &row.fitted.detail,
            ));
        }
        let style = json!({
            "alignItems": "center", "flexDirection": "row", "height": 1, "width": "100%"
        });
        json!(["box", {"style": style}, cells])
    }

    fn recorded_view(row: &Value) -> EffortSuggestionPanelView {
        let efforts: Vec<TuiEffortOption> = serde_json::from_value(row["list"].clone()).unwrap();
        effort_suggestion_panel(
            row["contentWidth"].as_f64(),
            row["currentEffort"].as_str().unwrap(),
            &efforts,
            row["selectedIndex"].as_i64().unwrap(),
        )
    }

    #[test]
    fn the_panel_is_drawn_as_recorded() {
        let draw = |row: &Value| Some(effort_suggestion_panel_node(&recorded_view(row)));
        assert_eq!(drawn_trees("effortPanel", draw), 30);
    }

    #[test]
    fn the_panel_draws_the_recorded_tree() {
        let rows = components_record("effortPanel");
        assert_eq!(rows.len(), 30);
        for row in rows {
            let view = recorded_view(&row);
            let mut trees: Vec<Value> = view.rows.iter().map(row_tree).collect();
            if let Some(empty) = view.empty {
                let style = json!({
                    "fg": PaletteColor::Warning.hex(), "height": 1, "width": "100%"
                });
                trees.push(json!(["text", {"style": style}, [empty]]));
            }
            assert_eq!(
                panel_box(view.title, view.height, &trees),
                row["tree"],
                "{row}"
            );
        }
    }
}
