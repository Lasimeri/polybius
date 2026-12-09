//! Port of `apps/zcode-cli/packages/tui/src/types.ts` (355 lines), in part: the selection types a
//! command hands the TUI to draw as a list to choose from ([`TuiSelection`], [`TuiSelectionItem`],
//! [`TuiSelectionPlacement`]); the chat screen's `/resume` menu is one (lanes/t3/STATUS.md).
//!
//! Not ported yet: `TuiSelectionInput` and `TuiSelectionPending` (an item that asks for typed
//! input, or runs its command while the panel waits): no selection of the screen has such an
//! item, so [`TuiSelectionItem`] has no `input` and no `pending` field. The options, prompt,
//! event and restored-transcript types: the screen keeps its own (polybius `chat_*`).

/// Where the TUI draws a selection (`placement`): `"action"` in place of the input area, as the
/// approval panel; `"composer"` above the input box, which stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiSelectionPlacement {
    /// `"action"`.
    Action,
    /// `"composer"`.
    Composer,
}

/// One row of a selection (`TuiSelectionItem`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiSelectionItem {
    /// What choosing the row submits (`/resume <id>`).
    pub command: String,
    /// Why the row cannot be chosen (drawn muted, Enter shows the reason).
    pub disabled_reason: Option<String>,
    /// The row's identity (the React key).
    pub id: String,
    /// More texts the filter matches (`keywords`; empty when the original has none).
    pub keywords: Vec<String>,
    /// The detail in parentheses after `secondary`.
    pub meta: Option<String>,
    /// The row's name.
    pub primary: String,
    /// The detail.
    pub secondary: Option<String>,
}

/// A list to choose from (`TuiSelection`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiSelection {
    /// The text in place of the rows when none is left (`emptyMessage`).
    pub empty_message: String,
    /// `filterable`: `Some(false)` turns typing to filter off.
    pub filterable: Option<bool>,
    /// The help after the filter on the helper line.
    pub help: Option<String>,
    /// The rows.
    pub items: Vec<TuiSelectionItem>,
    /// Where it is drawn (`None`: as `"action"`).
    pub placement: Option<TuiSelectionPlacement>,
    /// The first text row.
    pub prompt: String,
    /// The row selected when it opens (`selectedIndex`, 0 when `None`).
    pub selected_index: Option<i64>,
    /// The title in the top border.
    pub title: String,
}
