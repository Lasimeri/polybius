//! Port of `apps/zcode-cli/packages/tui/src/app-selection-keyboard.ts`: the keys of an open
//! selection ([`handle_selection_key`]), its filter ([`filter_selection_items`]), the window of
//! rows that follows the selected row ([`visible_selection_item_window`]), and the two helpers
//! the question panel uses too: [`clamp_index`] and [`printable_key`], with [`TuiKeyEvent`], the
//! fields of opentui's `KeyEvent` the TUI's key handlers read.
//!
//! Differences: the React state setters are a `&mut Option<SelectionState>` (set to `None` when
//! the selection closes) and two callbacks, the status text and the submitted command. Backspace
//! removes the filter's last character (the original's `slice(0, -1)` removes one UTF-16 unit:
//! for a character outside the Basic Multilingual Plane it leaves half of a surrogate pair, which
//! a Rust string cannot hold).
//!
//! Not ported: the input and pending modes (`handleSelectionInputKey`,
//! `handlePendingSelectionKey`, `selectionInputDisplayValue`, the item's `input` and `pending`
//! branches of `submitSelectedItem`): no selection of the screen has an item that asks for typed
//! input or waits for a pending command (`crate::types` names the types left out).

/// A key as opentui reports it (`KeyEvent`): its name (`"return"`, `"escape"`, `"up"`,
/// `"space"`, `"a"`, `"1"`, ...), the modifiers, and the text it typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TuiKeyEvent {
    /// The key's name (letters in lower case; Shift is in `shift`).
    pub name: String,
    /// Ctrl was held.
    pub ctrl: bool,
    /// Meta (Alt) was held.
    pub meta: bool,
    /// Shift was held.
    pub shift: bool,
    /// The text the key produced.
    pub sequence: String,
}

impl TuiKeyEvent {
    /// A key with only a name (`return`, `up`, ...), no modifiers and no text.
    pub fn named(name: &str) -> TuiKeyEvent {
        TuiKeyEvent {
            name: name.to_string(),
            ..TuiKeyEvent::default()
        }
    }
}

/// `index` kept inside `0..length` (0 for an empty list).
pub fn clamp_index(index: i64, length: usize) -> usize {
    if length == 0 {
        return 0;
    }
    index.clamp(0, length as i64 - 1) as usize
}

/// The character a key types, if it types one: none with Ctrl or Meta; a space for `space`; a
/// one-character name (upper case with Shift); else a one-character sequence.
pub fn printable_key(key: &TuiKeyEvent) -> Option<String> {
    if key.ctrl || key.meta {
        return None;
    }
    if key.name == "space" {
        return Some(" ".to_string());
    }
    if utf16_len(&key.name) == 1 && key.name.as_str() >= " " {
        return Some(if key.shift {
            key.name.to_uppercase()
        } else {
            key.name.clone()
        });
    }
    if utf16_len(&key.sequence) == 1 && key.sequence.as_str() >= " " {
        return Some(key.sequence.clone());
    }
    None
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

use crate::app_model::SelectionState;
use crate::types::TuiSelectionItem;

/// `DEFAULT_PENDING_CANCEL_STATUS`, the status after Escape closed a selection.
pub const SELECTION_CANCELLED_STATUS: &str = "Selection cancelled.";
/// `DEFAULT_FILTER_CLEAR_STATUS`, the status after Ctrl+U cleared the filter.
pub const FILTER_CLEARED_STATUS: &str = "Selection filter cleared.";
/// The status of Enter while no row is left.
pub const NO_MATCHING_ITEM_STATUS: &str = "No matching item to select.";

/// `filterSelectionItems`: every row while the selection is not filterable; else the rows one of
/// whose texts (primary, secondary, meta, command, keywords) holds the filter, ignoring case
/// (`matchesText`: a blank filter keeps every row).
pub fn filter_selection_items(selection: &SelectionState) -> Vec<&TuiSelectionItem> {
    let items = selection.selection.items.iter();
    if selection.selection.filterable == Some(false) {
        return items.collect();
    }
    items
        .filter(|item| {
            let mut values = vec![
                item.primary.as_str(),
                item.secondary.as_deref().unwrap_or(""),
                item.meta.as_deref().unwrap_or(""),
                item.command.as_str(),
            ];
            values.extend(item.keywords.iter().map(String::as_str));
            matches_text(&selection.filter, &values)
        })
        .collect()
}

/// `matchesText` (state.ts): a blank query matches everything; else a case-insensitive
/// substring of one of the values.
fn matches_text(query: &str, values: &[&str]) -> bool {
    let normalized = query
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_lowercase();
    if normalized.is_empty() {
        return true;
    }
    values
        .iter()
        .any(|value| value.to_lowercase().contains(&normalized))
}

/// The rows a panel draws ([`visible_selection_item_window`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionItemWindow<'a, T> {
    /// The rows drawn.
    pub items: &'a [T],
    /// The selected row among them.
    pub selected_index: usize,
    /// The index of the first drawn row in the whole list.
    pub start_index: usize,
}

/// `visibleSelectionItemWindow`: at most `max_visible` rows of `items`, the first page until the
/// selected row passes its end, then the page that ends with the selected row.
pub fn visible_selection_item_window<T>(
    items: &[T],
    selected_index: usize,
    max_visible: usize,
) -> SelectionItemWindow<'_, T> {
    if items.is_empty() || max_visible == 0 {
        return SelectionItemWindow {
            items: &[],
            selected_index: 0,
            start_index: 0,
        };
    }
    let selected = clamp_index(selected_index as i64, items.len());
    let visible_count = max_visible.min(items.len());
    let max_start_index = items.len() - visible_count;
    let start_index = (selected + 1)
        .saturating_sub(visible_count)
        .min(max_start_index);
    SelectionItemWindow {
        items: &items[start_index..start_index + visible_count],
        selected_index: selected - start_index,
        start_index,
    }
}

/// `handleSelectionKey` for a selection without input or pending rows: Escape closes it
/// (`Selection cancelled.`); Up and Down move the selected row, stopping at both ends; Backspace
/// removes the filter's last character and Ctrl+U clears it (`Selection filter cleared.`), both
/// selecting the first row; Enter chooses the selected row ([`submit_selected_item`]); a
/// printable key appends to the filter and selects the first row. Filter keys do nothing while
/// the selection is not filterable; every other key does nothing.
pub fn handle_selection_key(
    key: &TuiKeyEvent,
    selection: &mut Option<SelectionState>,
    set_status: &mut dyn FnMut(String),
    submit_value: &mut dyn FnMut(String),
) {
    let Some(current) = selection.as_mut() else {
        return;
    };
    if key.name == "escape" {
        *selection = None;
        set_status(SELECTION_CANCELLED_STATUS.to_string());
        return;
    }
    let visible = filter_selection_items(current).len();
    let filterable = current.selection.filterable != Some(false);
    match key.name.as_str() {
        "up" => {
            current.selected_index = clamp_index(current.selected_index as i64 - 1, visible);
        }
        "down" => {
            current.selected_index = clamp_index(current.selected_index as i64 + 1, visible);
        }
        "backspace" => {
            if filterable {
                current.filter.pop();
                current.selected_index = 0;
            }
        }
        "u" if key.ctrl => {
            if filterable {
                current.filter.clear();
                current.selected_index = 0;
                set_status(FILTER_CLEARED_STATUS.to_string());
            }
        }
        "return" => submit_selected_item(selection, set_status, submit_value),
        _ => {
            if let Some(character) = printable_key(key).filter(|_| filterable) {
                current.filter.push_str(&character);
                current.selected_index = 0;
            }
        }
    }
}

/// `submitSelectedItem` for rows without input or pending: no row left keeps the selection
/// (`No matching item to select.`); a disabled row keeps it with its reason as the status; else
/// the selection closes, the status is `Selected <primary>.` and the row's command is submitted.
fn submit_selected_item(
    selection: &mut Option<SelectionState>,
    set_status: &mut dyn FnMut(String),
    submit_value: &mut dyn FnMut(String),
) {
    let Some(current) = selection.as_ref() else {
        return;
    };
    let visible = filter_selection_items(current);
    let Some(item) = visible
        .get(clamp_index(current.selected_index as i64, visible.len()))
        .copied()
    else {
        set_status(NO_MATCHING_ITEM_STATUS.to_string());
        return;
    };
    if let Some(reason) = &item.disabled_reason {
        set_status(reason.clone());
        return;
    }
    let status = format!("Selected {}.", item.primary);
    let command = item.command.clone();
    *selection = None;
    set_status(status);
    submit_value(command);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_keys_and_clamping_follow_the_original() {
        let key = |name: &str, shift: bool, ctrl: bool, sequence: &str| TuiKeyEvent {
            name: name.to_string(),
            ctrl,
            meta: false,
            shift,
            sequence: sequence.to_string(),
        };
        assert_eq!(
            printable_key(&key("a", false, false, "a")),
            Some("a".to_string())
        );
        assert_eq!(
            printable_key(&key("i", true, false, "I")),
            Some("I".to_string())
        );
        assert_eq!(
            printable_key(&key("space", false, false, " ")),
            Some(" ".to_string())
        );
        assert_eq!(printable_key(&key("u", false, true, "")), None);
        assert_eq!(printable_key(&key("return", false, false, "\r")), None);
        assert_eq!(
            printable_key(&key("", false, false, "x")),
            Some("x".to_string())
        );
        assert_eq!(clamp_index(-1, 3), 0);
        assert_eq!(clamp_index(5, 3), 2);
        assert_eq!(clamp_index(1, 0), 0);
    }

    use crate::app_selection_state::create_selection_state;
    use crate::types::TuiSelection;

    /// The seven placeholder rows of lanes/t3/resume_menu_probe.ts (titles, ids, a directory).
    fn seven() -> SelectionState {
        let titles = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta"];
        let items = titles
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let id = format!("sess_probe_{:02}_{title}", index + 1);
                TuiSelectionItem {
                    command: format!("/resume {id}"),
                    disabled_reason: None,
                    keywords: vec![
                        "/work/project".to_string(),
                        title.to_string(),
                        String::new(),
                    ],
                    meta: Some("2026-12-02 12:00 | root".to_string()),
                    primary: title.to_string(),
                    secondary: Some(format!("{id} | /work/project")),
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

    fn press(
        selection: &mut Option<SelectionState>,
        key: TuiKeyEvent,
    ) -> (Vec<String>, Vec<String>) {
        let (mut statuses, mut submitted) = (Vec::new(), Vec::new());
        handle_selection_key(
            &key,
            selection,
            &mut |text| statuses.push(text),
            &mut |command| submitted.push(command),
        );
        (statuses, submitted)
    }

    fn typed(text: &str) -> TuiKeyEvent {
        TuiKeyEvent {
            name: text.to_string(),
            sequence: text.to_string(),
            ..TuiKeyEvent::default()
        }
    }

    fn shown(selection: &SelectionState) -> (Vec<String>, usize) {
        let visible = filter_selection_items(selection);
        let window = visible_selection_item_window(&visible, selection.selected_index, 5);
        (
            window
                .items
                .iter()
                .map(|item| item.primary.clone())
                .collect(),
            window.selected_index,
        )
    }

    #[test]
    fn the_keys_move_filter_choose_and_cancel_as_the_original() {
        // lanes/t3/resume_menu_probe.ts P1 to P7 (seven rows, five drawn).
        let mut open = Some(seven());
        assert_eq!(
            shown(open.as_ref().unwrap()),
            (
                vec!["alpha", "beta", "gamma", "delta", "epsilon"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                0
            )
        );
        for _ in 0..2 {
            press(&mut open, TuiKeyEvent::named("down"));
        }
        assert_eq!(shown(open.as_ref().unwrap()).1, 2);
        for _ in 0..4 {
            press(&mut open, TuiKeyEvent::named("down"));
        }
        // P3: the window keeps the selected row last (gamma to eta, `> eta`); P3b: it stops.
        let p3 = shown(open.as_ref().unwrap());
        assert_eq!(p3.0, ["gamma", "delta", "epsilon", "zeta", "eta"]);
        assert_eq!(p3.1, 4);
        press(&mut open, TuiKeyEvent::named("down"));
        assert_eq!(open.as_ref().unwrap().selected_index, 6);
        // P4: `ta` keeps beta, delta, zeta, eta and selects the first.
        press(&mut open, typed("t"));
        press(&mut open, typed("a"));
        assert_eq!(open.as_ref().unwrap().filter, "ta");
        assert_eq!(
            shown(open.as_ref().unwrap()),
            (
                vec!["beta", "delta", "zeta", "eta"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                0
            )
        );
        // P4b: Ctrl+U clears it.
        let ctrl_u = TuiKeyEvent {
            ctrl: true,
            ..TuiKeyEvent::named("u")
        };
        assert_eq!(press(&mut open, ctrl_u).0, ["Selection filter cleared."]);
        assert_eq!(open.as_ref().unwrap().filter, "");
        // P4c and P4d: no row left; Enter keeps the selection.
        for character in ["z", "z", "z"] {
            press(&mut open, typed(character));
        }
        assert!(shown(open.as_ref().unwrap()).0.is_empty());
        let (statuses, submitted) = press(&mut open, TuiKeyEvent::named("return"));
        assert_eq!(statuses, ["No matching item to select."]);
        assert!(submitted.is_empty() && open.is_some());
        // P4e: Backspace three times; P5: Escape closes.
        for _ in 0..3 {
            press(&mut open, TuiKeyEvent::named("backspace"));
        }
        assert_eq!(shown(open.as_ref().unwrap()).0.len(), 5);
        assert_eq!(
            press(&mut open, TuiKeyEvent::named("escape")).0,
            ["Selection cancelled."]
        );
        assert!(open.is_none());
        // P7: Down twice and Enter submits the third row's command and closes.
        let mut open = Some(seven());
        press(&mut open, TuiKeyEvent::named("down"));
        press(&mut open, TuiKeyEvent::named("down"));
        let (statuses, submitted) = press(&mut open, TuiKeyEvent::named("return"));
        assert_eq!(statuses, ["Selected gamma."]);
        assert_eq!(submitted, ["/resume sess_probe_03_gamma"]);
        assert!(open.is_none());
        // Up stops at the first row; a key while closed does nothing.
        let mut open = Some(seven());
        press(&mut open, TuiKeyEvent::named("up"));
        assert_eq!(open.as_ref().unwrap().selected_index, 0);
        let mut closed = None;
        assert_eq!(
            press(&mut closed, TuiKeyEvent::named("return")),
            (Vec::new(), Vec::new())
        );
    }

    #[test]
    fn a_disabled_row_and_a_selection_without_filter() {
        let mut state = seven();
        state.selection.items[0].disabled_reason = Some("busy".to_string());
        state.selection.filterable = Some(false);
        let mut open = Some(state);
        let (statuses, submitted) = press(&mut open, TuiKeyEvent::named("return"));
        assert_eq!(statuses, ["busy"]);
        assert!(submitted.is_empty() && open.is_some());
        press(&mut open, typed("z"));
        assert_eq!(open.as_ref().unwrap().filter, "");
        assert_eq!(filter_selection_items(open.as_ref().unwrap()).len(), 7);
    }

    #[test]
    fn the_window_follows_the_selected_row() {
        let rows = [0, 1, 2, 3, 4, 5, 6];
        let window = visible_selection_item_window(&rows, 0, 5);
        assert_eq!(
            (window.items, window.selected_index, window.start_index),
            (&rows[0..5], 0, 0)
        );
        let window = visible_selection_item_window(&rows, 6, 5);
        assert_eq!(
            (window.items, window.selected_index, window.start_index),
            (&rows[2..7], 4, 2)
        );
        let window = visible_selection_item_window(&rows, 99, 5);
        assert_eq!(window.start_index, 2);
        let window = visible_selection_item_window(&rows[..3], 2, 5);
        assert_eq!((window.items.len(), window.selected_index), (3, 2));
        let none: [u8; 0] = [];
        assert!(visible_selection_item_window(&none, 3, 5).items.is_empty());
        assert!(visible_selection_item_window(&rows, 3, 0).items.is_empty());
    }
}
