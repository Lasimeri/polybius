//! Port of `apps/zcode-cli/packages/tui/src/app-model-suggestion-panel.tsx`: the panel with the
//! models that match the `/model` command being typed.
//!
//! Differences: the component is in two parts, a [`ModelSuggestionPanelView`] and its element tree
//! ([`model_suggestion_panel_node`]); what every such box has in common is said in
//! `app_effort_suggestion_panel`. The free columns stand between the note and the provider, at
//! least two when there is a provider.

use zc_term::node::{Align, Node};

use crate::app_components::{cells, panel_node, text_node, unshrunk};
use crate::app_effort_suggestion_panel::empty_row_node;
use crate::app_input::visible_model_option_window;
use crate::app_model_ref::model_option_value;
use crate::app_terminal_width::{display_width, truncate_display};
use crate::theme::PaletteColor;
use crate::types::TuiModelOption;

const MODEL_OPTION_VISIBLE_COUNT: i64 = 8;
const MODEL_OPTION_PANEL_CHROME_ROWS: usize = 2;
const MODEL_OPTION_ROW_HEIGHT: usize = 1;
/// `MODEL_ROW_SELECTOR_WIDTH`: `> ` or two spaces.
pub const MODEL_ROW_SELECTOR_WIDTH: usize = 2;
/// `MODEL_ROW_PROVIDER_GAP_WIDTH`: the least room before the provider.
pub const MODEL_ROW_PROVIDER_GAP_WIDTH: usize = 2;
const MODEL_ROW_MIN_CONTENT_WIDTH: f64 = 8.0;
const MODEL_ROW_MIN_MODEL_WIDTH: usize = 8;
const MODEL_ROW_FALLBACK_CONTENT_WIDTH: usize = 80;
const MODEL_ROW_MAX_PROVIDER_RATIO: f64 = 0.4;

/// `FittedModelOptionRow`: a row's texts cut to the content width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FittedModelOptionRow {
    /// Why it cannot be chosen, and `current`, behind two spaces (empty: not shown).
    pub meta: String,
    /// The model's name.
    pub model: String,
    /// The provider's name (empty: not shown).
    pub provider: String,
    /// Its display width.
    pub provider_width: usize,
}

/// `ModelSuggestionRow`: the selector (accent when selected, else muted), the model (accent when
/// selected, else text), the note (muted), the provider at the right edge (muted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSuggestionRow {
    /// The texts.
    pub fitted: FittedModelOptionRow,
    /// The row is the highlighted one.
    pub selected: bool,
}

impl ModelSuggestionRow {
    /// The text before the model.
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

    /// The model's colour.
    pub fn model_fg(&self) -> PaletteColor {
        if self.selected {
            PaletteColor::Accent
        } else {
            PaletteColor::Text
        }
    }

    /// The least width of the free columns before the provider.
    pub fn gap_width(&self) -> usize {
        if self.fitted.provider.is_empty() {
            0
        } else {
            MODEL_ROW_PROVIDER_GAP_WIDTH
        }
    }
}

/// What the panel draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSuggestionPanelView {
    /// The title in the top border.
    pub title: &'static str,
    /// The box's height, its border included.
    pub height: usize,
    /// The rows, top to bottom.
    pub rows: Vec<ModelSuggestionRow>,
    /// The text in their place when there is none (in `warning`).
    pub empty: Option<&'static str>,
}

/// `ModelSuggestionPanel` in a box whose content is `content_width` columns wide (none: 80).
pub fn model_suggestion_panel(
    content_width: Option<f64>,
    current_model: &str,
    models: &[TuiModelOption],
    selected_index: i64,
) -> ModelSuggestionPanelView {
    let visible = visible_model_option_window(models, selected_index, MODEL_OPTION_VISIBLE_COUNT);
    let row_content_width = normalize_model_row_content_width(content_width);
    let rows: Vec<ModelSuggestionRow> = visible
        .items
        .iter()
        .enumerate()
        .map(|(index, model)| ModelSuggestionRow {
            fitted: fit_model_option_row(
                model,
                model_option_value(model) == current_model,
                row_content_width,
            ),
            selected: index == visible.selected_index,
        })
        .collect();
    ModelSuggestionPanelView {
        title: "Models",
        height: MODEL_OPTION_PANEL_CHROME_ROWS + rows.len().max(1) * MODEL_OPTION_ROW_HEIGHT,
        empty: rows.is_empty().then_some("No matching models."),
        rows,
    }
}

/// The element tree of the panel, with the free row under it.
pub fn model_suggestion_panel_node(view: &ModelSuggestionPanelView) -> Node {
    let rows = view.rows.iter().map(|row| {
        let fitted = &row.fitted;
        let gap = cells(row.gap_width());
        let mut parts = vec![
            text_node(row.selector(), row.selector_fg()).w(cells(MODEL_ROW_SELECTOR_WIDTH)),
            text_node(&fitted.model, row.model_fg()).min_width(1),
        ];
        if !fitted.meta.is_empty() {
            parts.push(unshrunk(&fitted.meta, PaletteColor::Muted));
        }
        parts.push(Node::column(Vec::new()).flex(1).min_width(gap));
        if !fitted.provider.is_empty() {
            parts.push(unshrunk(&fitted.provider, PaletteColor::Muted));
        }
        Node::row(parts).align(Align::Center).h(1)
    });
    let rows = rows.chain(view.empty.map(empty_row_node)).collect();
    panel_node(view.title, PaletteColor::Border, view.height, 0, rows)
}

/// `value || fallback`.
fn or_else<'a>(value: Option<&'a str>, fallback: &'a str) -> &'a str {
    value.filter(|text| !text.is_empty()).unwrap_or(fallback)
}

/// `modelOptionDisplayParts` and `fitModelOptionRow`: the provider takes at most 40 % and leaves
/// the model eight columns; the note is shown when the model keeps eight beside it.
fn fit_model_option_row(
    model: &TuiModelOption,
    current: bool,
    content_width: usize,
) -> FittedModelOptionRow {
    let notes = [
        model.disabled_reason.as_deref().unwrap_or_default(),
        if current { "current" } else { "" },
    ];
    let notes: Vec<&str> = notes.into_iter().filter(|note| !note.is_empty()).collect();
    let provider = or_else(model.provider_label.as_deref(), &model.ref_.provider_id);
    let provider = truncate_display(provider, provider_column_budget(provider, content_width));
    let provider_width = display_width(&provider);
    let provider_gap_width = if provider.is_empty() {
        0
    } else {
        MODEL_ROW_PROVIDER_GAP_WIDTH
    };
    let left_budget = content_width
        .saturating_sub(MODEL_ROW_SELECTOR_WIDTH + provider_gap_width + provider_width);
    let mut meta = if notes.is_empty() {
        String::new()
    } else {
        format!("  {}", notes.join(" | "))
    };
    let mut meta_width = display_width(&meta);
    if left_budget < meta_width + MODEL_ROW_MIN_MODEL_WIDTH {
        meta.clear();
        meta_width = 0;
    }
    FittedModelOptionRow {
        meta,
        model: truncate_display(
            or_else(Some(&model.label), &model.ref_.model_id),
            left_budget - meta_width,
        ),
        provider,
        provider_width,
    }
}

fn provider_column_budget(provider: &str, content_width: usize) -> usize {
    if provider.is_empty() {
        return 0;
    }
    let provider_max = (content_width as f64 * MODEL_ROW_MAX_PROVIDER_RATIO).floor() as usize;
    provider_max.min(content_width.saturating_sub(
        MODEL_ROW_SELECTOR_WIDTH + MODEL_ROW_PROVIDER_GAP_WIDTH + MODEL_ROW_MIN_MODEL_WIDTH,
    ))
}

fn normalize_model_row_content_width(content_width: Option<f64>) -> usize {
    match content_width {
        Some(width) if width.is_finite() => width.floor().max(MODEL_ROW_MIN_CONTENT_WIDTH) as usize,
        _ => MODEL_ROW_FALLBACK_CONTENT_WIDTH,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_components::tests::drawn_trees;
    use crate::app_effort_command::tests::components_record;
    use crate::app_file_mention_panel::tests::panel_box;

    /// A recorded width: a number, `"Infinity"`, or none.
    pub(crate) fn recorded_width(value: &Value) -> Option<f64> {
        if value == "Infinity" {
            Some(f64::INFINITY)
        } else {
            value.as_f64()
        }
    }

    /// The box of one suggestion row around its cells.
    pub(crate) fn suggestion_row_box(cells: &[Value]) -> Value {
        let style = json!({
            "alignItems": "center", "flexDirection": "row", "height": 1, "width": "100%"
        });
        json!(["box", {"style": style}, cells])
    }

    /// The text in a panel without rows.
    pub(crate) fn empty_row(text: &str) -> Value {
        let style = json!({"fg": PaletteColor::Warning.hex(), "height": 1, "width": "100%"});
        json!(["text", {"style": style}, [text]])
    }

    fn row_tree(row: &ModelSuggestionRow) -> Value {
        let fitted = &row.fitted;
        let muted = PaletteColor::Muted.hex();
        let selector = json!({
            "fg": row.selector_fg().hex(), "flexShrink": 0, "width": MODEL_ROW_SELECTOR_WIDTH
        });
        let model = json!({"fg": row.model_fg().hex(), "flexShrink": 1, "minWidth": 1});
        let mut cells = vec![
            json!(["text", {"style": selector}, [row.selector()]]),
            json!(["text", {"style": model}, [fitted.model]]),
        ];
        if !fitted.meta.is_empty() {
            let style = json!({"fg": muted, "flexShrink": 0});
            cells.push(json!(["text", {"style": style}, [fitted.meta]]));
        }
        let gap = json!({"flexGrow": 1, "minWidth": row.gap_width()});
        cells.push(json!(["box", {"style": gap}, []]));
        if !fitted.provider.is_empty() {
            let style = json!({"fg": muted, "flexShrink": 0, "width": fitted.provider_width});
            cells.push(json!(["text", {"style": style}, [fitted.provider]]));
        }
        suggestion_row_box(&cells)
    }

    fn recorded_view(row: &Value) -> ModelSuggestionPanelView {
        let models: Vec<TuiModelOption> = serde_json::from_value(row["models"].clone()).unwrap();
        model_suggestion_panel(
            recorded_width(&row["contentWidth"]),
            row["currentModel"].as_str().unwrap(),
            &models,
            row["selectedIndex"].as_i64().unwrap(),
        )
    }

    #[test]
    fn the_panel_is_drawn_as_recorded() {
        let draw = |row: &Value| Some(model_suggestion_panel_node(&recorded_view(row)));
        assert_eq!(drawn_trees("modelPanel", draw), 72);
    }

    #[test]
    fn the_panel_draws_the_recorded_tree() {
        let rows = components_record("modelPanel");
        assert_eq!(rows.len(), 72);
        for row in rows {
            let view = recorded_view(&row);
            let mut trees: Vec<Value> = view.rows.iter().map(row_tree).collect();
            trees.extend(view.empty.map(empty_row));
            let tree = panel_box(view.title, view.height, &trees);
            assert_eq!(tree, row["tree"], "{} {}", row["name"], row["contentWidth"]);
        }
    }
}
