//! Port of `apps/zcode-cli/packages/tui/src/theme/index.ts`: the names of the theme modules
//! `defaults`, `legacy-palette`, `state`, `terminal` and `types`, re-exported.
//!
//! `BUILTIN_TUI_THEMES` is `builtin_tui_theme` and `isTuiThemeMode` is `tui_theme_mode` (see
//! their files).

pub use super::defaults::{DARK_TUI_THEME, LIGHT_TUI_THEME, builtin_tui_theme};
pub use super::legacy_palette::{PaletteColor, palette, theme_to_legacy_palette};
pub use super::state::{
    active_tui_theme, get_active_tui_theme_mode, resolve_tui_theme_mode, set_active_tui_theme_mode,
    tui_theme_mode,
};
pub use super::terminal::{
    TerminalColors, TerminalThemeRenderer, infer_theme_mode_from_terminal_colors,
    resolve_initial_terminal_theme_mode,
};
pub use super::types::{TuiLegacyPalette, TuiThemeMode, TuiThemePreference, TuiThemeTokens};
