//! Port of `apps/zcode-cli/packages/tui/src/app-selection-state.ts`: [`create_selection_state`],
//! a selection as a command hands it over, opened with an empty filter and its selected row kept
//! inside the list.

use crate::app_model::SelectionState;
use crate::app_selection_keyboard::clamp_index;
use crate::types::TuiSelection;

/// `createSelectionState`: `None` without a selection; else the selection with an empty filter
/// and `selectedIndex` (0 when not given) clamped to its rows.
pub fn create_selection_state(selection: Option<TuiSelection>) -> Option<SelectionState> {
    let selection = selection?;
    let selected_index = clamp_index(selection.selected_index.unwrap_or(0), selection.items.len());
    Some(SelectionState {
        selection,
        filter: String::new(),
        input: None,
        pending: None,
        selected_index,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TuiSelectionItem;

    fn item(id: &str) -> TuiSelectionItem {
        TuiSelectionItem {
            command: format!("/resume {id}"),
            disabled_reason: None,
            id: id.to_string(),
            input: None,
            keywords: Vec::new(),
            meta: None,
            pending: None,
            primary: id.to_string(),
            secondary: None,
        }
    }

    fn selection(count: usize, selected_index: Option<i64>) -> TuiSelection {
        TuiSelection {
            empty_message: "none".to_string(),
            filterable: None,
            help: None,
            items: (0..count).map(|index| item(&format!("s{index}"))).collect(),
            placement: None,
            prompt: "Choose.".to_string(),
            selected_index,
            title: "T".to_string(),
        }
    }

    #[test]
    fn a_selection_opens_with_an_empty_filter_and_a_clamped_row() {
        assert_eq!(create_selection_state(None), None);
        let opened = create_selection_state(Some(selection(3, None))).unwrap();
        assert_eq!((opened.filter.as_str(), opened.selected_index), ("", 0));
        assert_eq!(opened.selection, selection(3, None));
        let past = create_selection_state(Some(selection(3, Some(9)))).unwrap();
        assert_eq!(past.selected_index, 2);
        let before = create_selection_state(Some(selection(3, Some(-4)))).unwrap();
        assert_eq!(before.selected_index, 0);
        let empty = create_selection_state(Some(selection(0, Some(2)))).unwrap();
        assert_eq!(empty.selected_index, 0);
    }
}
