//! Port of `apps/zcode-cli/packages/tui/src/app-queued-inputs.tsx`: the queue panel above the
//! input box (inputs sent while a turn runs) and the list helpers the event handling uses.
//!
//! The React component is in two parts: [`queued_input_panel`] returns what the panel shows
//! (title, hint, the numbered rows, the `+ n more queued` row, its height),
//! [`queued_input_panel_node`] its element tree.

use zc_i18n::types::TuiCopy;
use zc_term::node::{Align, Node};

use crate::app_components::{cells, panel_node, text_node, unshrunk};
use crate::app_model::QueuedInput;
use crate::app_terminal_width::truncate_display;
use crate::theme::PaletteColor;

/// `QUEUED_INPUT_VISIBLE_COUNT`: rows shown before `+ n more queued`.
pub const QUEUED_INPUT_VISIBLE_COUNT: usize = 3;
const QUEUED_INPUT_PANEL_CHROME_ROWS: usize = 2;
const QUEUED_INPUT_HINT_ROWS: usize = 1;
const QUEUED_INPUT_ROW_HEIGHT: usize = 1;
/// `QUEUED_INPUT_INDEX_WIDTH`: the column of `1.`, `2.`, ...
pub const QUEUED_INPUT_INDEX_WIDTH: usize = 4;
const QUEUED_INPUT_FALLBACK_CONTENT_WIDTH: usize = 80;
const QUEUED_INPUT_MIN_CONTENT_WIDTH: usize = 12;

/// One numbered row (`QueuedInputRow`): the index in the accent colour, then the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedInputRow {
    /// `1.` padded to [`QUEUED_INPUT_INDEX_WIDTH`] columns.
    pub index_label: String,
    /// The input, cut to the row's width with `...`.
    pub text: String,
}

/// What `QueuedInputPanel` draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedInputPanel {
    /// The box title (`copy.input.queuedTitle(count)`, ` Queue (n) `).
    pub title: String,
    /// The muted first row (`copy.input.queuedSubmitHint`).
    pub hint: String,
    /// The first [`QUEUED_INPUT_VISIBLE_COUNT`] inputs.
    pub rows: Vec<QueuedInputRow>,
    /// `copy.input.queuedMore(hidden)` when more are queued.
    pub more: Option<String>,
    /// The box height with its border (`queuedInputPanelHeight`); the original adds one row of
    /// margin under it.
    pub height: usize,
}

/// `QueuedInputPanel`: nothing for an empty queue.
pub fn queued_input_panel(
    inputs: &[QueuedInput],
    content_width: Option<usize>,
    copy: &TuiCopy,
) -> Option<QueuedInputPanel> {
    if inputs.is_empty() {
        return None;
    }
    let visible = &inputs[..inputs.len().min(QUEUED_INPUT_VISIBLE_COUNT)];
    let hidden_count = inputs.len() - visible.len();
    let row_content_width = normalize_queued_input_content_width(content_width);
    let text_width = QUEUED_INPUT_MIN_CONTENT_WIDTH
        .max(row_content_width.saturating_sub(QUEUED_INPUT_INDEX_WIDTH));
    let rows = visible
        .iter()
        .enumerate()
        .map(|(index, input)| QueuedInputRow {
            index_label: format!(
                "{:<width$}",
                format!("{}.", index + 1),
                width = QUEUED_INPUT_INDEX_WIDTH
            ),
            text: truncate_display(&input.text, text_width),
        })
        .collect();
    Some(QueuedInputPanel {
        title: (copy.input.queued_title)(count_i64(inputs.len())),
        hint: copy.input.queued_submit_hint.to_string(),
        rows,
        more: (hidden_count > 0).then(|| (copy.input.queued_more)(count_i64(hidden_count))),
        height: queued_input_panel_height(inputs.len()),
    })
}

/// The element tree of the panel, with the free row under it.
pub fn queued_input_panel_node(panel: &QueuedInputPanel) -> Node {
    let mut rows = vec![text_node(&panel.hint, PaletteColor::Muted)];
    rows.extend(panel.rows.iter().map(|row| {
        Node::row(vec![
            text_node(&row.index_label, PaletteColor::Accent).w(cells(QUEUED_INPUT_INDEX_WIDTH)),
            // The original asks for `flexShrink: 1` too, which its width overrules (recorded).
            unshrunk(&row.text, PaletteColor::Text),
        ])
        .align(Align::Center)
        .h(cells(QUEUED_INPUT_ROW_HEIGHT))
    }));
    let more = panel.more.iter();
    rows.extend(more.map(|more| text_node(more, PaletteColor::Muted)));
    panel_node(&panel.title, PaletteColor::Border, panel.height, 0, rows)
}

fn count_i64(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// `upsertQueuedInput`: appends a new id; replaces the text of a known one (keeping the old
/// text when `preserve_existing_text` and it is not empty).
pub fn upsert_queued_input(
    current: &[QueuedInput],
    input: QueuedInput,
    preserve_existing_text: bool,
) -> Vec<QueuedInput> {
    let Some(at) = current.iter().position(|item| item.id == input.id) else {
        let mut next = current.to_vec();
        next.push(input);
        return next;
    };
    let existing = &current[at];
    let text = if preserve_existing_text && !existing.text.is_empty() {
        existing.text.clone()
    } else {
        input.text
    };
    let mut next = current.to_vec();
    next[at] = QueuedInput { id: input.id, text };
    next
}

/// `removeQueuedInputs`.
pub fn remove_queued_inputs(current: &[QueuedInput], ids: &[String]) -> Vec<QueuedInput> {
    current
        .iter()
        .filter(|input| !ids.contains(&input.id))
        .cloned()
        .collect()
}

/// `queuedInputPanelHeight`: border (2), hint (1), up to three rows, the `more` row.
pub fn queued_input_panel_height(input_count: usize) -> usize {
    let visible_count = input_count.min(QUEUED_INPUT_VISIBLE_COUNT);
    let hidden_rows = usize::from(input_count > visible_count);
    QUEUED_INPUT_PANEL_CHROME_ROWS
        + QUEUED_INPUT_HINT_ROWS
        + visible_count * QUEUED_INPUT_ROW_HEIGHT
        + hidden_rows
}

/// `normalizeQueuedInputContentWidth`: 80 without a width, at least 12.
fn normalize_queued_input_content_width(content_width: Option<usize>) -> usize {
    content_width.map_or(QUEUED_INPUT_FALLBACK_CONTENT_WIDTH, |width| {
        QUEUED_INPUT_MIN_CONTENT_WIDTH.max(width)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_components::tests::{panel_frames, unequal_panel_rows};
    use crate::app_locale::default_tui_copy;

    fn input(id: &str, text: &str) -> QueuedInput {
        QueuedInput {
            id: id.to_string(),
            text: text.to_string(),
        }
    }

    /// The English texts, the numbering and the cut pinned by lanes/t3/queue_probe.ts (`copy.*`,
    /// `row.*`); the `more` row and the heights from the panel's constants.
    #[test]
    fn the_panel_numbers_cuts_and_counts_as_the_original() {
        let copy = default_tui_copy();
        assert_eq!(queued_input_panel(&[], Some(40), copy), None);
        let one = queued_input_panel(&[input("a", "second prompt")], Some(40), copy).unwrap();
        assert_eq!(one.title, " Queue (1) ");
        assert_eq!(one.hint, "Submitted after the next tool call.");
        assert_eq!(
            one.rows,
            [QueuedInputRow {
                index_label: "1.  ".to_string(),
                text: "second prompt".to_string()
            }]
        );
        assert_eq!((one.more.as_deref(), one.height), (None, 4));
        let five: Vec<QueuedInput> = (1..=5)
            .map(|n| input(&n.to_string(), &"x".repeat(30)))
            .collect();
        let panel = queued_input_panel(&five, Some(20), copy).unwrap();
        assert_eq!(panel.title, " Queue (5) ");
        assert_eq!(panel.rows.len(), 3);
        assert_eq!(panel.rows[2].index_label, "3.  ");
        // 20 columns minus the index column: 16 cells, cut with `...`.
        assert_eq!(panel.rows[0].text, format!("{}...", "x".repeat(13)));
        assert_eq!(panel.more.as_deref(), Some("+ 2 more queued"));
        assert_eq!(panel.height, 7);
        // At least 12 cells of text; 80 columns without a width.
        let narrow = queued_input_panel(&five, Some(5), copy).unwrap();
        assert_eq!(narrow.rows[0].text, format!("{}...", "x".repeat(9)));
        let wide = queued_input_panel(&five, None, copy).unwrap();
        assert_eq!(wide.rows[0].text, "x".repeat(30));
        assert_eq!(
            (1..=5).map(queued_input_panel_height).collect::<Vec<_>>(),
            [4, 5, 6, 7, 7]
        );
    }

    /// The `queue` panels of lanes/t18/panel_frames_probe.out, every row.
    #[test]
    fn the_panel_is_drawn_as_recorded() {
        let frames = panel_frames("panel", "queue");
        assert_eq!(frames.len(), 16);
        for frame in &frames {
            let inputs: Vec<QueuedInput> = frame["props"]["inputs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|one| input(one["id"].as_str().unwrap(), one["text"].as_str().unwrap()))
                .collect();
            let width = frame["contentWidth"].as_u64().map(|width| width as usize);
            let panel = queued_input_panel(&inputs, width, default_tui_copy()).unwrap();
            let unequal = unequal_panel_rows(queued_input_panel_node(&panel), frame);
            assert!(unequal.is_empty(), "{width:?} {unequal:#?}");
        }
    }

    #[test]
    fn upsert_and_remove_keep_the_order() {
        let list = upsert_queued_input(&[], input("a", "one"), false);
        let list = upsert_queued_input(&list, input("b", "two"), false);
        let list = upsert_queued_input(&list, input("a", "uno"), false);
        assert_eq!(list, [input("a", "uno"), input("b", "two")]);
        let kept = upsert_queued_input(&list, input("b", "dos"), true);
        assert_eq!(kept, [input("a", "uno"), input("b", "two")]);
        assert_eq!(
            remove_queued_inputs(&kept, &["a".to_string()]),
            [input("b", "two")]
        );
    }
}
