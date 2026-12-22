//! Port of `apps/zcode-cli/packages/tui/src/app-selection-keyboard.ts`: the keys of an open
//! selection ([`handle_selection_key`]) with its text field and its waiting state, its filter
//! ([`filter_selection_items`]), the window of rows that follows the selected row
//! ([`visible_selection_item_window`]), and the two helpers the question panel uses too:
//! [`clamp_index`] and [`printable_key`], with [`TuiKeyEvent`], the fields of opentui's
//! `KeyEvent` the TUI's key handlers read.
//!
//! Differences: the React state setters are a `&mut Option<SelectionState>` (set to `None` when
//! the selection closes) and callbacks: the status text, the submitted command with its options,
//! the cancelling of a pending one. Backspace removes the filter's last character (the original's
//! `slice(0, -1)` removes one UTF-16 unit: for a character outside the Basic Multilingual Plane
//! it leaves half of a surrogate pair, which a Rust string cannot hold).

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

use crate::app_model::{
    ActiveSelectionInput, ActiveSelectionPending, SelectionState, SubmitValueOptions,
};
use crate::types::TuiSelectionItem;

/// `DEFAULT_INPUT_CANCEL_STATUS`, the status after Escape left the text field.
pub const INPUT_CANCELLED_STATUS: &str = "Input cancelled.";
/// `DEFAULT_INPUT_EMPTY_STATUS`, the status of Enter on an empty text field.
pub const INPUT_REQUIRED_STATUS: &str = "Input is required.";
/// `DEFAULT_INPUT_CLEAR_STATUS`, the status after Ctrl+U in the text field.
pub const INPUT_CLEARED_STATUS: &str = "Input cleared.";
/// `INPUT_COMMAND_SEPARATOR`, between the row's command and the typed text.
const INPUT_COMMAND_SEPARATOR: &str = " ";
/// `MASK_CHAR`.
const MASK_CHAR: &str = "*";
/// `MAX_MASK_WIDTH`.
const MAX_MASK_WIDTH: usize = 24;
/// `CONTROL_KEY_NAMES`: keys whose sequence is no text.
const CONTROL_KEY_NAMES: [&str; 13] = [
    "backspace",
    "delete",
    "down",
    "end",
    "escape",
    "home",
    "left",
    "pagedown",
    "pageup",
    "return",
    "right",
    "tab",
    "up",
];

/// `DEFAULT_PENDING_CANCEL_STATUS`, the status after Escape closed a selection.
pub const SELECTION_CANCELLED_STATUS: &str = "Selection cancelled.";
/// `DEFAULT_FILTER_CLEAR_STATUS`, the status after Ctrl+U cleared the filter.
pub const FILTER_CLEARED_STATUS: &str = "Selection filter cleared.";
/// The status of Enter while no row is left.
pub const NO_MATCHING_ITEM_STATUS: &str = "No matching item to select.";

/// `filterSelectionItems`: every row while the selection is not filterable; else the rows one of
/// whose texts (primary, secondary, meta, command, the first two rows of its text field,
/// keywords) holds the filter, ignoring case (`matchesText`: a blank filter keeps every row).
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
            if let Some(input) = &item.input {
                values.push(&input.primary);
                values.extend(input.secondary.as_deref());
            }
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

/// `handleSelectionKey`: while a row's command is pending only Escape does something, and an open
/// text field takes every key. Else Escape closes the selection (`Selection cancelled.`); Up and
/// Down move the selected row, stopping at both ends; Backspace removes the filter's last
/// character and Ctrl+U clears it (`Selection filter cleared.`), both selecting the first row;
/// Enter chooses the selected row ([`submit_selected_item`]); a printable key appends to the
/// filter and selects the first row. Filter keys do nothing while the selection is not
/// filterable; every other key does nothing.
pub fn handle_selection_key(
    key: &TuiKeyEvent,
    selection: &mut Option<SelectionState>,
    set_status: &mut dyn FnMut(String),
    submit_value: &mut dyn FnMut(String, Option<SubmitValueOptions>),
    cancel_pending_selection: Option<&mut dyn FnMut()>,
) {
    let Some(current) = selection.as_mut() else {
        return;
    };
    if current.pending.is_some() {
        handle_pending_selection_key(key, current, set_status, cancel_pending_selection);
        return;
    }
    if current.input.is_some() {
        handle_selection_input_key(key, selection, set_status, submit_value);
        return;
    }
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

/// `selectionInputDisplayValue`: the placeholder while nothing is typed; a masked value as
/// asterisks, at most 24 and then `...`.
pub fn selection_input_display_value(input: &ActiveSelectionInput) -> String {
    if input.value.is_empty() {
        return input.input.placeholder.clone().unwrap_or_default();
    }
    if input.input.mask != Some(true) {
        return input.value.clone();
    }
    let length = utf16_len(&input.value);
    let suffix = if length > MAX_MASK_WIDTH { "..." } else { "" };
    format!("{}{suffix}", MASK_CHAR.repeat(length.min(MAX_MASK_WIDTH)))
}

/// `handlePendingSelectionKey`: Escape cancels the running command and shows the rows again.
fn handle_pending_selection_key(
    key: &TuiKeyEvent,
    current: &mut SelectionState,
    set_status: &mut dyn FnMut(String),
    cancel_pending_selection: Option<&mut dyn FnMut()>,
) {
    if key.name != "escape" {
        return;
    }
    if let Some(cancel) = cancel_pending_selection {
        cancel();
    }
    let status = current
        .pending
        .take()
        .and_then(|active| active.pending.cancel_status);
    set_status(status.unwrap_or_else(|| SELECTION_CANCELLED_STATUS.to_string()));
}

/// `handleSelectionInputKey`: Escape leaves the text field; Enter submits the row's command and
/// the trimmed text (an empty one is refused); Backspace and Ctrl+U edit it; any text is typed.
fn handle_selection_input_key(
    key: &TuiKeyEvent,
    selection: &mut Option<SelectionState>,
    set_status: &mut dyn FnMut(String),
    submit_value: &mut dyn FnMut(String, Option<SubmitValueOptions>),
) {
    let Some(current) = selection.as_mut() else {
        return;
    };
    let Some(active) = current.input.as_mut() else {
        return;
    };
    let or = |status: &Option<String>, default: &str| {
        status.clone().unwrap_or_else(|| default.to_string())
    };
    match key.name.as_str() {
        "escape" => {
            let status = or(&active.input.cancel_status, INPUT_CANCELLED_STATUS);
            current.input = None;
            set_status(status);
        }
        "return" => {
            let value = active
                .value
                .trim_matches(zc_json::number::is_js_whitespace)
                .to_string();
            if value.is_empty() {
                set_status(or(&active.input.empty_status, INPUT_REQUIRED_STATUS));
                return;
            }
            let selected = format!("Selected {}.", active.input.primary);
            let status = or(&active.input.submit_status, &selected);
            let command = format!("{}{INPUT_COMMAND_SEPARATOR}{value}", active.command);
            *selection = None;
            set_status(status);
            submit_value(command, None);
        }
        "backspace" => {
            active.value.pop();
        }
        "u" if key.ctrl => {
            active.value.clear();
            set_status(or(&active.input.clear_status, INPUT_CLEARED_STATUS));
        }
        _ => {
            if let Some(text) = printable_input_text(key) {
                active.value.push_str(&text);
            }
        }
    }
}

/// `printableInputText`: a printable key's character; else the whole sequence (a paste) when it
/// holds no control character and the key is no control key.
fn printable_input_text(key: &TuiKeyEvent) -> Option<String> {
    if let Some(character) = printable_key(key) {
        return Some(character);
    }
    if key.ctrl || key.meta || CONTROL_KEY_NAMES.contains(&key.name.as_str()) {
        return None;
    }
    let printable = |char: char| char >= ' ' && char != '\u{7f}';
    (!key.sequence.is_empty() && key.sequence.chars().all(printable)).then(|| key.sequence.clone())
}

/// `submitSelectedItem`: no row left keeps the selection (`No matching item to select.`); a
/// disabled row keeps it with its reason as the status; a row with `input` opens its text field
/// and one with `pending` waits while its command runs, both with the filter cleared; else the
/// selection closes, the status is `Selected <primary>.` and the row's command is submitted.
fn submit_selected_item(
    selection: &mut Option<SelectionState>,
    set_status: &mut dyn FnMut(String),
    submit_value: &mut dyn FnMut(String, Option<SubmitValueOptions>),
) {
    let Some(current) = selection.as_mut() else {
        return;
    };
    let visible = filter_selection_items(current);
    let selected_index = clamp_index(current.selected_index as i64, visible.len());
    let Some(item) = visible.get(selected_index).copied().cloned() else {
        set_status(NO_MATCHING_ITEM_STATUS.to_string());
        return;
    };
    if let Some(reason) = &item.disabled_reason {
        set_status(reason.clone());
        return;
    }
    if let Some(input) = item.input {
        let status = input.status.clone();
        current.filter.clear();
        current.input = Some(ActiveSelectionInput {
            input,
            command: item.command,
            item_id: item.id,
            value: String::new(),
        });
        current.selected_index = selected_index;
        set_status(status.unwrap_or_else(|| format!("Enter {}.", item.primary)));
        return;
    }
    let selected = format!("Selected {}.", item.primary);
    if let Some(pending) = item.pending {
        let status = pending.status.clone().unwrap_or(selected);
        let options = SubmitValueOptions {
            abort_status: pending.cancel_status.clone(),
            preserve_selection: Some(true),
        };
        current.filter.clear();
        current.pending = Some(ActiveSelectionPending {
            pending,
            command: item.command.clone(),
            item_id: item.id,
        });
        current.selected_index = selected_index;
        set_status(status);
        submit_value(item.command, Some(options));
        return;
    }
    *selection = None;
    set_status(selected);
    submit_value(item.command, None);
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
                    input: None,
                    pending: None,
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
            &mut |command, _| submitted.push(command),
            None,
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

    /// lanes/t18/tui_helpers_probe.out, `selectionKeys`: ten key sequences on rows with a text
    /// field, a pending command and a disabled reason; after every key the state, the text the
    /// field shows and the panel's text elements with their colours.
    #[test]
    fn text_fields_and_pending_rows_are_the_originals() {
        use crate::app_locale::default_tui_copy;
        use crate::app_selection_panel::{panel_texts, selection_panel};
        use serde_json::{Value, json};

        let record = include_str!("../../../lanes/t18/tui_helpers_probe.out");
        let rows = |label: &str| -> Vec<Value> {
            let head = format!("{label}\t");
            let lines = record.lines().filter_map(|line| line.strip_prefix(&head));
            lines.map(|l| serde_json::from_str(l).unwrap()).collect()
        };
        let text = |value: &Value| value.as_str().map(str::to_string);
        let items: Vec<TuiSelectionItem> = rows("selectionItems")[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| TuiSelectionItem {
                command: text(&item["command"]).unwrap(),
                disabled_reason: text(&item["disabledReason"]),
                id: text(&item["id"]).unwrap(),
                input: serde_json::from_value(item["input"].clone()).unwrap(),
                keywords: Vec::new(),
                meta: text(&item["meta"]),
                pending: serde_json::from_value(item["pending"].clone()).unwrap(),
                primary: text(&item["primary"]).unwrap(),
                secondary: text(&item["secondary"]),
            })
            .collect();
        let cases = rows("selectionKeys");
        assert_eq!(cases.len(), 10);
        for case in cases {
            let label = &case["label"];
            let mut open = create_selection_state(Some(TuiSelection {
                empty_message: "None".to_string(),
                filterable: None,
                help: None,
                items: items.clone(),
                placement: None,
                prompt: "How?".to_string(),
                selected_index: None,
                title: "Login".to_string(),
            }));
            let trace = std::cell::RefCell::new(Vec::<Value>::new());
            let states = case["states"].as_array().unwrap();
            for (key, state) in case["keys"].as_array().unwrap().iter().zip(states) {
                let key = TuiKeyEvent {
                    name: text(&key["name"]).unwrap(),
                    ctrl: key["ctrl"] == json!(true),
                    meta: key["meta"] == json!(true),
                    shift: key["shift"] == json!(true),
                    sequence: text(&key["sequence"]).unwrap(),
                };
                handle_selection_key(
                    &key,
                    &mut open,
                    &mut |status| trace.borrow_mut().push(json!(["status", status])),
                    &mut |value, options| {
                        let options = options.map(|options| {
                            json!({"abortStatus": options.abort_status,
                                   "preserveSelection": options.preserve_selection})
                        });
                        trace.borrow_mut().push(json!(["submit", value, options]));
                    },
                    Some(&mut || trace.borrow_mut().push(json!(["cancelPending"]))),
                );
                let active = |texts: Value, command: &str, id: &str, value: Option<&str>| {
                    let mut texts = texts;
                    texts["command"] = json!(command);
                    texts["itemId"] = json!(id);
                    if let Some(value) = value {
                        texts["value"] = json!(value);
                    }
                    texts
                };
                let input = open.as_ref().and_then(|open| open.input.as_ref());
                let pending = open.as_ref().and_then(|open| open.pending.as_ref());
                let seen = json!({
                    "filter": open.as_ref().map(|open| &open.filter),
                    "selectedIndex": open.as_ref().map(|open| open.selected_index),
                    "input": input.map(|at| {
                        active(json!(at.input), &at.command, &at.item_id, Some(&at.value))
                    }),
                    "pending": pending.map(|at| {
                        active(json!(at.pending), &at.command, &at.item_id, None)
                    }),
                    "display": input.map(selection_input_display_value),
                    "rows": open.as_ref().map(|open| {
                        panel_texts(&selection_panel(open, Some(40), default_tui_copy()))
                    }),
                });
                assert_eq!(&seen, state, "{label} after {key:?}");
            }
            assert_eq!(json!(trace.into_inner()), case["trace"], "{label}");
        }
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
