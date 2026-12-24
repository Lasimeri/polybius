//! Port of `apps/zcode-cli/packages/tui/src/app-selection-panel.tsx`: the panel of an open
//! selection ([`selection_panel`]): a box with the selection's title, the prompt, the helper line
//! (`filter: <filter or -> | <help>`), then at most five rows of the filtered list (the window
//! that follows the selected row), each `> ` or two spaces, the name, and right-aligned the
//! detail cut to 55% of the content width; the empty text in place of the rows when none is left.
//! While a row's text field is open, or its command runs, the box holds that row's texts instead.
//!
//! Differences: the React component is in two parts, a [`SelectionPanelView`] (title, border
//! colour, the box's fixed height, the text rows and the item rows with their palette colours)
//! and its element tree, [`selection_panel_node`]. `primaryColumnBudget` is the original's inline
//! expression of `fitSelectionRow`, named here ([`primary_column_budget`]) so that the screen can
//! reserve room in it.

use zc_i18n::types::{TuiCopy, TuiSelectionFilterLineInput};
use zc_term::node::Node;

use crate::app_approval_panel::ApprovalRowTone;
use crate::app_components::{cells, panel_node, text_node, unshrunk};
use crate::app_effort_suggestion_panel::detail_row_node;
use crate::app_model::{ActiveSelectionInput, ActiveSelectionPending, SelectionState};
use crate::app_selection_keyboard::{
    filter_selection_items, selection_input_display_value, visible_selection_item_window,
};
use crate::app_terminal_width::{display_width, truncate_display};
use crate::theme::PaletteColor;
use crate::types::TuiSelectionItem;

/// `PANEL_CHROME_ROWS`: the border and the padding, above and below.
pub const PANEL_CHROME_ROWS: usize = 4;
/// `CHOICE_PANEL_HEIGHT`: the box's fixed height.
pub const CHOICE_PANEL_HEIGHT: usize = PANEL_CHROME_ROWS + 7;
/// `SELECTION_VISIBLE_COUNT`: the rows of the list drawn at most.
pub const SELECTION_VISIBLE_COUNT: usize = 5;
/// `SELECTION_ROW_SELECTOR_WIDTH`: `> ` or two spaces.
pub const SELECTION_ROW_SELECTOR_WIDTH: usize = 2;
/// `SELECTION_ROW_DETAIL_GAP_WIDTH`: the least room between the name and the detail.
pub const SELECTION_ROW_DETAIL_GAP_WIDTH: usize = 2;
/// `SELECTION_ROW_MIN_CONTENT_WIDTH`.
pub const SELECTION_ROW_MIN_CONTENT_WIDTH: usize = 12;
/// `SELECTION_ROW_MIN_PRIMARY_WIDTH`: the name keeps at least this much beside a detail.
pub const SELECTION_ROW_MIN_PRIMARY_WIDTH: usize = 8;
/// `SELECTION_ROW_FALLBACK_CONTENT_WIDTH`: the content width when none is known.
pub const SELECTION_ROW_FALLBACK_CONTENT_WIDTH: usize = 80;
/// `SELECTION_ROW_MAX_DETAIL_RATIO`: the detail takes at most this share of the content width.
pub const SELECTION_ROW_MAX_DETAIL_RATIO: f64 = 0.55;

/// A row's name and detail cut to the content width (`FittedSelectionRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FittedSelectionRow {
    /// The detail (empty: none, and no gap).
    pub detail: String,
    /// Its display width.
    pub detail_width: usize,
    /// The name.
    pub primary: String,
}

/// One row inside the box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionPanelRow {
    /// A text row: the prompt (`palette.text`), the helper line (`palette.muted`), the empty
    /// text (`palette.warning`), or a row of a text field or a running command. The original's
    /// text elements wrap by words.
    Text {
        /// The palette colour.
        fg: ApprovalRowTone,
        /// The text.
        text: String,
    },
    /// A row of the list (`SelectionRow`): `> ` (accent) or two spaces (muted), the name
    /// (accent when selected, muted when disabled, else text), the detail right-aligned (muted).
    Item {
        /// The item's id (the element's key).
        key: String,
        /// The row is the selected one.
        selected: bool,
        /// The item has a disabled reason.
        disabled: bool,
        /// The name and the detail, cut.
        fitted: FittedSelectionRow,
    },
}

/// What the panel draws (the `box` of `SelectionPanel`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionPanelView {
    /// The title in the top border.
    pub title: String,
    /// The border colour (`palette.accent`).
    pub border: ApprovalRowTone,
    /// The box's height ([`CHOICE_PANEL_HEIGHT`]).
    pub height: usize,
    /// The rows inside the box, top to bottom.
    pub rows: Vec<SelectionPanelRow>,
}

/// `SelectionPanel` for `selection` in a box whose content is `content_width` columns wide
/// (`None`: [`SELECTION_ROW_FALLBACK_CONTENT_WIDTH`]).
pub fn selection_panel(
    selection: &SelectionState,
    content_width: Option<usize>,
    copy: &TuiCopy,
) -> SelectionPanelView {
    let row_content_width = normalize_selection_content_width(content_width);
    let rows = if let Some(input) = &selection.input {
        input_selection_content(input, row_content_width)
    } else if let Some(pending) = &selection.pending {
        pending_selection_content(pending)
    } else {
        selection_content(selection, copy, row_content_width)
    };
    SelectionPanelView {
        title: selection.selection.title.clone(),
        border: ApprovalRowTone::Accent,
        height: CHOICE_PANEL_HEIGHT,
        rows,
    }
}

/// The element tree of the panel, with the free row under it.
pub fn selection_panel_node(view: &SelectionPanelView) -> Node {
    let rows = view.rows.iter().map(|row| match row {
        SelectionPanelRow::Text { fg, text } => text_node(text, fg.color()),
        SelectionPanelRow::Item {
            selected,
            disabled,
            fitted,
            ..
        } => {
            let (selector, selector_fg, primary_fg) = match (selected, disabled) {
                (true, _) => ("> ", PaletteColor::Accent, PaletteColor::Accent),
                (false, true) => ("  ", PaletteColor::Muted, PaletteColor::Muted),
                (false, false) => ("  ", PaletteColor::Muted, PaletteColor::Text),
            };
            detail_row_node(
                text_node(selector, selector_fg).w(cells(SELECTION_ROW_SELECTOR_WIDTH)),
                unshrunk(&fitted.primary, primary_fg),
                &fitted.detail,
                SELECTION_ROW_DETAIL_GAP_WIDTH,
            )
        }
    });
    panel_node(
        &view.title,
        view.border.color(),
        view.height,
        1,
        rows.collect(),
    )
}

/// A text row, `None` for an absent or empty text.
fn text_row(fg: ApprovalRowTone, text: Option<&str>) -> Option<SelectionPanelRow> {
    let text = text.filter(|text| !text.is_empty())?.to_string();
    Some(SelectionPanelRow::Text { fg, text })
}

/// `inputSelectionContent`: the field's texts around `> <value>`, which is cut to the width.
fn input_selection_content(
    active: &ActiveSelectionInput,
    row_content_width: usize,
) -> Vec<SelectionPanelRow> {
    let line = format!("> {}", selection_input_display_value(active));
    let input_color = if active.value.is_empty() {
        ApprovalRowTone::Muted
    } else {
        ApprovalRowTone::Text
    };
    let field = SelectionPanelRow::Text {
        fg: input_color,
        text: truncate_display(&line, row_content_width),
    };
    let primary = SelectionPanelRow::Text {
        fg: ApprovalRowTone::Accent,
        text: active.input.primary.clone(),
    };
    [
        Some(primary),
        text_row(ApprovalRowTone::Muted, active.input.secondary.as_deref()),
        Some(field),
        text_row(ApprovalRowTone::Muted, active.input.help.as_deref()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// `pendingSelectionContent`.
fn pending_selection_content(active: &ActiveSelectionPending) -> Vec<SelectionPanelRow> {
    let primary = SelectionPanelRow::Text {
        fg: ApprovalRowTone::Accent,
        text: active.pending.primary.clone(),
    };
    [
        Some(primary),
        text_row(ApprovalRowTone::Muted, active.pending.secondary.as_deref()),
        text_row(ApprovalRowTone::Muted, active.pending.help.as_deref()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// `selectionContent`: the prompt, the helper line, then the window of rows or the empty text.
fn selection_content(
    selection: &SelectionState,
    copy: &TuiCopy,
    row_content_width: usize,
) -> Vec<SelectionPanelRow> {
    let visible = filter_selection_items(selection);
    let window =
        visible_selection_item_window(&visible, selection.selected_index, SELECTION_VISIBLE_COUNT);
    let mut rows = vec![
        SelectionPanelRow::Text {
            fg: ApprovalRowTone::Text,
            text: selection.selection.prompt.clone(),
        },
        SelectionPanelRow::Text {
            fg: ApprovalRowTone::Muted,
            text: selection_helper_text(selection, copy),
        },
    ];
    if window.items.is_empty() {
        rows.push(SelectionPanelRow::Text {
            fg: ApprovalRowTone::Warning,
            text: selection.selection.empty_message.clone(),
        });
    } else {
        rows.extend(
            window
                .items
                .iter()
                .enumerate()
                .map(|(index, item)| SelectionPanelRow::Item {
                    key: item.id.clone(),
                    selected: index == window.selected_index,
                    disabled: item.disabled_reason.is_some(),
                    fitted: fit_selection_row(
                        &selection_row_detail(item, copy),
                        &item.primary,
                        row_content_width,
                    ),
                }),
        );
    }
    rows
}

/// The text elements of a panel in drawing order, `[text, colour]`, as the probes write them.
#[cfg(test)]
pub(crate) fn panel_texts(view: &SelectionPanelView) -> Vec<serde_json::Value> {
    use crate::theme::PaletteColor;
    let hex = |tone: ApprovalRowTone| match tone {
        ApprovalRowTone::Warning => PaletteColor::Warning.hex(),
        ApprovalRowTone::Muted => PaletteColor::Muted.hex(),
        ApprovalRowTone::Accent => PaletteColor::Accent.hex(),
        ApprovalRowTone::Text => PaletteColor::Text.hex(),
    };
    let mut texts = Vec::new();
    for row in &view.rows {
        match row {
            SelectionPanelRow::Text { fg, text } => texts.push(serde_json::json!([text, hex(*fg)])),
            SelectionPanelRow::Item {
                selected,
                disabled,
                fitted,
                ..
            } => {
                let (mark, mark_tone, tone) = match (selected, disabled) {
                    (true, _) => ("> ", ApprovalRowTone::Accent, ApprovalRowTone::Accent),
                    (false, true) => ("  ", ApprovalRowTone::Muted, ApprovalRowTone::Muted),
                    (false, false) => ("  ", ApprovalRowTone::Muted, ApprovalRowTone::Text),
                };
                texts.push(serde_json::json!([mark, hex(mark_tone)]));
                texts.push(serde_json::json!([fitted.primary, hex(tone)]));
                if !fitted.detail.is_empty() {
                    texts.push(serde_json::json!([
                        fitted.detail,
                        hex(ApprovalRowTone::Muted)
                    ]));
                }
            }
        }
    }
    texts
}

/// `selectionHelperText`: the help alone while the selection is not filterable (else the copy's
/// default help); else the copy's filter line with the filter (`-` while empty) and the help.
pub fn selection_helper_text(selection: &SelectionState, copy: &TuiCopy) -> String {
    let help = selection.selection.help.as_deref();
    if selection.selection.filterable == Some(false) {
        return help.unwrap_or(copy.selection.default_help).to_string();
    }
    let filter = if selection.filter.is_empty() {
        copy.selection.no_filter
    } else {
        selection.filter.as_str()
    };
    (copy.selection.filter_line)(&TuiSelectionFilterLineInput { filter, help })
}

/// `selectionRowDetail`: the secondary text, the meta in parentheses and the disabled note,
/// those present, joined by two spaces.
pub fn selection_row_detail(item: &TuiSelectionItem, copy: &TuiCopy) -> String {
    let meta = item.meta.as_ref().map(|meta| format!("({meta})"));
    let disabled = item.disabled_reason.as_ref().map(|reason| {
        (copy.selection.disabled)(reason)
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_string()
    });
    [item.secondary.clone(), meta, disabled]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("  ")
}

/// `fitSelectionRow`: the detail cut to [`detail_column_budget`], the name cut to what is left
/// ([`primary_column_budget`]).
pub fn fit_selection_row(detail: &str, primary: &str, content_width: usize) -> FittedSelectionRow {
    let detail = truncate_display(detail, detail_column_budget(detail, content_width));
    let detail_width = display_width(&detail);
    let primary_budget = primary_column_budget(detail_width, content_width);
    FittedSelectionRow {
        detail,
        detail_width,
        primary: truncate_display(primary, primary_budget),
    }
}

/// The name's room in `fitSelectionRow`: the content width less the selector, the gap (when a
/// detail is drawn) and the detail; at least 1.
pub fn primary_column_budget(detail_width: usize, content_width: usize) -> usize {
    let gap = if detail_width > 0 {
        SELECTION_ROW_DETAIL_GAP_WIDTH
    } else {
        0
    };
    content_width
        .saturating_sub(SELECTION_ROW_SELECTOR_WIDTH + gap + detail_width)
        .max(1)
}

/// `detailColumnBudget`: 0 without a detail; else at most 55% of the content width (rounded
/// down) and no more than leaves the selector, the gap and eight columns of name.
pub fn detail_column_budget(detail: &str, content_width: usize) -> usize {
    if detail.is_empty() {
        return 0;
    }
    let detail_max = (content_width as f64 * SELECTION_ROW_MAX_DETAIL_RATIO).floor() as usize;
    let detail_budget = content_width.saturating_sub(
        SELECTION_ROW_SELECTOR_WIDTH
            + SELECTION_ROW_DETAIL_GAP_WIDTH
            + SELECTION_ROW_MIN_PRIMARY_WIDTH,
    );
    detail_max.min(detail_budget)
}

/// `normalizeSelectionContentWidth`: the fallback without a width; else at least
/// [`SELECTION_ROW_MIN_CONTENT_WIDTH`].
pub fn normalize_selection_content_width(content_width: Option<usize>) -> usize {
    content_width.map_or(SELECTION_ROW_FALLBACK_CONTENT_WIDTH, |width| {
        width.max(SELECTION_ROW_MIN_CONTENT_WIDTH)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_components::tests::{panel_frames, unequal_panel_rows};
    use crate::app_locale::default_tui_copy;
    use crate::app_selection_state::create_selection_state;
    use crate::types::TuiSelection;
    use serde_json::Value;

    /// The selection a `selection` panel of lanes/t18/panel_frames_probe.out was drawn from.
    fn recorded_selection(given: &Value) -> SelectionState {
        let text = |from: &Value, name: &str| from[name].as_str().map(str::to_string);
        let item = |one: &Value| TuiSelectionItem {
            command: text(one, "command").unwrap(),
            disabled_reason: text(one, "disabledReason"),
            id: text(one, "id").unwrap(),
            input: None,
            keywords: Vec::new(),
            meta: text(one, "meta"),
            pending: None,
            primary: text(one, "primary").unwrap(),
            secondary: text(one, "secondary"),
        };
        let row = |name: &str| given.get(name).filter(|row| !row.is_null()).cloned();
        SelectionState {
            selection: TuiSelection {
                empty_message: text(given, "emptyMessage").unwrap(),
                filterable: given["filterable"].as_bool(),
                help: text(given, "help"),
                items: given["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(item)
                    .collect(),
                placement: None,
                prompt: text(given, "prompt").unwrap(),
                selected_index: None,
                title: text(given, "title").unwrap(),
            },
            filter: text(given, "filter").unwrap(),
            input: row("input").map(|row| ActiveSelectionInput {
                command: text(&row, "command").unwrap(),
                item_id: text(&row, "itemId").unwrap(),
                value: text(&row, "value").unwrap(),
                input: serde_json::from_value(row).unwrap(),
            }),
            pending: row("pending").map(|row| ActiveSelectionPending {
                command: text(&row, "command").unwrap(),
                item_id: text(&row, "itemId").unwrap(),
                pending: serde_json::from_value(row).unwrap(),
            }),
            selected_index: given["selectedIndex"].as_u64().unwrap() as usize,
        }
    }

    /// Every row of the 30 panels.
    #[test]
    fn the_panel_is_drawn_as_recorded() {
        let frames = panel_frames("panel", "selection");
        assert_eq!(frames.len(), 30);
        let mut other = Vec::new();
        for (at, frame) in frames.iter().enumerate() {
            let selection = recorded_selection(&frame["props"]["selection"]);
            let width = frame["contentWidth"].as_u64().map(|width| width as usize);
            let view = selection_panel(&selection, width, default_tui_copy());
            for row in unequal_panel_rows(selection_panel_node(&view), frame) {
                other.push(format!("panel {at}, {} columns, {row}", frame["width"]));
            }
        }
        assert!(other.is_empty(), "{}", other.join("\n"));
    }

    /// The five rows of lanes/t3/resume_menu_frames_probe.ts (the directory a placeholder 40
    /// columns long, as long as the probe's is in its own frames: longer than the column).
    fn five(directory: &str) -> SelectionState {
        let items = ["alpha", "beta", "gamma", "delta", "epsilon"]
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let id = format!("sess_probe_{:02}_{title}", index + 1);
                let short = if id.len() <= 18 {
                    id.clone()
                } else {
                    format!("{}...", &id[..15])
                };
                TuiSelectionItem {
                    command: format!("/resume {id}"),
                    disabled_reason: None,
                    input: None,
                    pending: None,
                    keywords: vec![directory.to_string(), title.to_string(), String::new()],
                    meta: Some("2026-12-02 12:00 | root".to_string()),
                    primary: title.to_string(),
                    secondary: Some(format!("{short} | {directory}")),
                    id,
                }
            })
            .collect();
        create_selection_state(Some(TuiSelection {
            empty_message: "No saved sessions found for this directory.".to_string(),
            filterable: None,
            help: Some("Type to filter, Up/Down choose, Enter resumes, Esc cancels".to_string()),
            items,
            placement: None,
            prompt: "Choose a session to resume.".to_string(),
            selected_index: None,
            title: "Resume Session".to_string(),
        }))
        .unwrap()
    }

    fn texts(view: &SelectionPanelView) -> Vec<String> {
        view.rows
            .iter()
            .map(|row| match row {
                SelectionPanelRow::Text { text, .. } => text.clone(),
                SelectionPanelRow::Item {
                    selected, fitted, ..
                } => format!(
                    "{}{}|{}",
                    if *selected { "> " } else { "  " },
                    fitted.primary,
                    fitted.detail
                ),
            })
            .collect()
    }

    #[test]
    fn the_rows_are_the_originals_at_content_width_94_and_54() {
        let directory = format!("/{}", "d".repeat(39));
        let copy = default_tui_copy();
        let state = five(&directory);
        let view = selection_panel(&state, Some(94), copy);
        assert_eq!((view.title.as_str(), view.height), ("Resume Session", 11));
        assert_eq!(view.border, ApprovalRowTone::Accent);
        // Frame A1 of the probe: detail 51 columns, the directory's first 27 and `...`.
        let cut = format!("{}...", &directory[..27]);
        assert_eq!(
            texts(&view),
            [
                "Choose a session to resume.".to_string(),
                "filter: - | Type to filter, Up/Down choose, Enter resumes, Esc cancels"
                    .to_string(),
                format!("> alpha|sess_probe_01_a... | {cut}"),
                format!("  beta|sess_probe_02_beta | {cut}"),
                format!("  gamma|sess_probe_03_g... | {cut}"),
                format!("  delta|sess_probe_04_d... | {cut}"),
                format!("  epsilon|sess_probe_05_e... | {cut}"),
            ]
        );
        let SelectionPanelRow::Item { fitted, key, .. } = &view.rows[2] else {
            panic!("an item row");
        };
        assert_eq!(
            (fitted.detail_width, key.as_str()),
            (51, "sess_probe_01_alpha")
        );
        assert_eq!(primary_column_budget(51, 94), 39);
        // Frame E1 (content width 54): detail 29 columns, `/medi...` for the probe's directory.
        let narrow = selection_panel(&state, Some(54), copy);
        assert_eq!(
            texts(&narrow)[2],
            format!("> alpha|sess_probe_01_a... | {}...", &directory[..5])
        );
        // The empty text in place of the rows (frame D1), the filter on the helper line (B4).
        let mut none = state.clone();
        none.filter = "zzz".to_string();
        let view = selection_panel(&none, Some(94), copy);
        assert_eq!(
            texts(&view)[1..],
            [
                "filter: zzz | Type to filter, Up/Down choose, Enter resumes, Esc cancels"
                    .to_string(),
                "No saved sessions found for this directory.".to_string(),
            ]
        );
        assert_eq!(
            view.rows[2],
            SelectionPanelRow::Text {
                fg: ApprovalRowTone::Warning,
                text: "No saved sessions found for this directory.".to_string(),
            }
        );
    }

    #[test]
    fn the_budgets_follow_the_original() {
        assert_eq!(normalize_selection_content_width(None), 80);
        assert_eq!(normalize_selection_content_width(Some(5)), 12);
        assert_eq!(detail_column_budget("", 94), 0);
        assert_eq!(detail_column_budget("x", 94), 51);
        // 55% of 20 is 11, the name's eight columns leave 8.
        assert_eq!(detail_column_budget("x", 20), 8);
        assert_eq!(detail_column_budget("x", 12), 0);
        let fitted = fit_selection_row("a long detail", "name", 12);
        assert_eq!(
            fitted,
            FittedSelectionRow {
                detail: String::new(),
                detail_width: 0,
                primary: "name".to_string(),
            }
        );
        assert_eq!(primary_column_budget(0, 12), 10);
        assert_eq!(primary_column_budget(50, 12), 1);
    }

    #[test]
    fn the_detail_joins_secondary_meta_and_the_disabled_note() {
        let copy = default_tui_copy();
        let mut item = five("/d").selection.items[0].clone();
        assert_eq!(
            selection_row_detail(&item, copy),
            "sess_probe_01_a... | /d  (2026-12-02 12:00 | root)"
        );
        item.disabled_reason = Some("busy".to_string());
        item.secondary = None;
        assert_eq!(
            selection_row_detail(&item, copy),
            "(2026-12-02 12:00 | root)  [disabled: busy]"
        );
        let mut state = five("/d");
        state.selection.filterable = Some(false);
        assert_eq!(
            selection_helper_text(&state, copy),
            "Type to filter, Up/Down choose, Enter resumes, Esc cancels"
        );
        state.selection.help = None;
        assert_eq!(
            selection_helper_text(&state, copy),
            "Enter selects, Esc cancels"
        );
    }
}
