//! Port of `apps/zcode-cli/packages/tui/src/theme/state.ts`: the active theme mode, one for the
//! process as the original's module variable.
//!
//! `activeTuiTheme(mode = activeThemeMode)` takes an `Option`; `isTuiThemeMode(value)`, a type
//! guard over `unknown`, is [`tui_theme_mode`], which gives the mode a text names.

use std::sync::atomic::{AtomicU8, Ordering};

use super::defaults::{DEFAULT_TUI_THEME_MODE, builtin_tui_theme};
use super::types::{TuiThemeMode, TuiThemePreference, TuiThemeTokens};

static ACTIVE_THEME_MODE: AtomicU8 = AtomicU8::new(DEFAULT_TUI_THEME_MODE as u8);

/// `activeTuiTheme`: the theme of `mode`, or of the active mode.
pub fn active_tui_theme(mode: Option<TuiThemeMode>) -> &'static TuiThemeTokens {
    builtin_tui_theme(mode.unwrap_or_else(get_active_tui_theme_mode))
}

/// `getActiveTuiThemeMode`.
pub fn get_active_tui_theme_mode() -> TuiThemeMode {
    if ACTIVE_THEME_MODE.load(Ordering::Relaxed) == TuiThemeMode::Light as u8 {
        TuiThemeMode::Light
    } else {
        TuiThemeMode::Dark
    }
}

/// `setActiveTuiThemeMode`.
pub fn set_active_tui_theme_mode(mode: TuiThemeMode) {
    ACTIVE_THEME_MODE.store(mode as u8, Ordering::Relaxed);
}

/// `resolveTuiThemeMode`: an explicit preference, else the terminal's mode, else the default.
pub fn resolve_tui_theme_mode(
    preference: Option<TuiThemePreference>,
    terminal_theme_mode: Option<TuiThemeMode>,
) -> TuiThemeMode {
    match preference {
        Some(TuiThemePreference::Dark) => TuiThemeMode::Dark,
        Some(TuiThemePreference::Light) => TuiThemeMode::Light,
        Some(TuiThemePreference::Auto) | None => {
            terminal_theme_mode.unwrap_or(DEFAULT_TUI_THEME_MODE)
        }
    }
}

/// `isTuiThemeMode`: the mode `value` names, `None` for any other text.
pub fn tui_theme_mode(value: &str) -> Option<TuiThemeMode> {
    match value {
        "dark" => Some(TuiThemeMode::Dark),
        "light" => Some(TuiThemeMode::Light),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `resolve` line of lanes/t18/theme_probe.out.
    #[test]
    fn the_mode_is_resolved_as_the_original_does() {
        use TuiThemePreference as P;
        let mut found = Vec::new();
        for preference in [Some(P::Dark), Some(P::Light), Some(P::Auto), None] {
            for terminal in [Some(TuiThemeMode::Dark), Some(TuiThemeMode::Light), None] {
                found.push(resolve_tui_theme_mode(preference, terminal));
            }
        }
        let expected = include_str!("../../../../lanes/t18/theme_probe.out")
            .lines()
            .find_map(|line| line.strip_prefix("resolve\t"))
            .unwrap();
        assert_eq!(serde_json::to_string(&found).unwrap(), expected);
        assert_eq!(tui_theme_mode("light"), Some(TuiThemeMode::Light));
        assert_eq!(tui_theme_mode("auto"), None);
        assert_eq!(
            active_tui_theme(Some(TuiThemeMode::Light)).mode,
            TuiThemeMode::Light
        );
    }
}
