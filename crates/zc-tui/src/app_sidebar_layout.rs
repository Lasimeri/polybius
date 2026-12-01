//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-layout.ts`: the sidebar's widths.
//!
//! Ported: `SIDEBAR_WIDTH`, `SIDEBAR_HORIZONTAL_PADDING_COLUMNS`, `SIDEBAR_CONTENT_WIDTH`. Not
//! ported yet: the sidebar controller (preference, narrow overlay, section expansion and their
//! React hook) and the overlay colour: the chat screen keeps its own sidebar switch (F4) and
//! breakpoint (lanes/t3/STATUS.md).

/// The sidebar's width in columns.
pub const SIDEBAR_WIDTH: usize = 42;
/// The padding on each side.
pub const SIDEBAR_HORIZONTAL_PADDING_COLUMNS: usize = 1;
/// The columns of text inside the padding.
pub const SIDEBAR_CONTENT_WIDTH: usize = SIDEBAR_WIDTH - SIDEBAR_HORIZONTAL_PADDING_COLUMNS * 2;
