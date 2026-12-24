//! Port of `apps/zcode-cli/packages/tui/src/theme/legacy-palette.ts`: the small palette the views
//! read, always the active theme's.
//!
//! The original's `palette` is a proxy whose every read asks the active theme; here it is a
//! function ([`palette`]). A view value names a colour by its key, [`PaletteColor`] (the keys of
//! `LEGACY_PALETTE_KEYS`), so that it does not hold a colour of a theme that changes later;
//! [`PaletteColor::hex`] is the read. [`terminal_color`] is what the terminal library of the
//! original does with a colour's text when it draws.

use zc_term::cell::{Color, Style};

use super::state::active_tui_theme;
use super::types::{TuiLegacyPalette, TuiThemeTokens};

/// `themeToLegacyPalette`.
pub fn theme_to_legacy_palette(theme: &TuiThemeTokens) -> TuiLegacyPalette {
    TuiLegacyPalette {
        accent: theme.accent,
        background: theme.background,
        border: theme.border,
        danger: theme.error,
        muted: theme.text_muted,
        panel: theme.background_panel,
        panel_alt: theme.background_element,
        success: theme.success,
        text: theme.text,
        user_message_background: theme.background_message_user,
        warning: theme.warning,
    }
}

/// `palette`: the palette of the active theme.
pub fn palette() -> TuiLegacyPalette {
    theme_to_legacy_palette(active_tui_theme(None))
}

/// The colour of a `#rrggbb` text; any other text is the terminal's own colour.
pub fn terminal_color(hex: &str) -> Color {
    hex.strip_prefix('#')
        .filter(|digits| digits.len() == 6)
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        .map_or(Color::Default, Color::from_hex)
}

/// A style with the foreground `hex` (the `fg` of an element's style).
pub fn foreground(hex: &str) -> Style {
    Style::new().fg(terminal_color(hex))
}

/// A style with the background `hex` (the `backgroundColor` of a box's style).
pub fn background(hex: &str) -> Style {
    Style::new().bg(terminal_color(hex))
}

/// A key of [`TuiLegacyPalette`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaletteColor {
    /// `accent`.
    Accent,
    /// `background`.
    Background,
    /// `border`.
    Border,
    /// `danger`.
    Danger,
    /// `muted`.
    Muted,
    /// `panel`.
    Panel,
    /// `panelAlt`.
    PanelAlt,
    /// `success`.
    Success,
    /// `text`.
    Text,
    /// `userMessageBackground`.
    UserMessageBackground,
    /// `warning`.
    Warning,
}

/// `LEGACY_PALETTE_KEYS`.
pub const LEGACY_PALETTE_KEYS: [PaletteColor; 11] = [
    PaletteColor::Accent,
    PaletteColor::Background,
    PaletteColor::Border,
    PaletteColor::Danger,
    PaletteColor::Muted,
    PaletteColor::Panel,
    PaletteColor::PanelAlt,
    PaletteColor::Success,
    PaletteColor::Text,
    PaletteColor::UserMessageBackground,
    PaletteColor::Warning,
];

impl PaletteColor {
    /// The colour in the active theme.
    pub fn hex(self) -> &'static str {
        self.of(&palette())
    }

    /// The colour in `palette`.
    pub fn of(self, palette: &TuiLegacyPalette) -> &'static str {
        match self {
            PaletteColor::Accent => palette.accent,
            PaletteColor::Background => palette.background,
            PaletteColor::Border => palette.border,
            PaletteColor::Danger => palette.danger,
            PaletteColor::Muted => palette.muted,
            PaletteColor::Panel => palette.panel,
            PaletteColor::PanelAlt => palette.panel_alt,
            PaletteColor::Success => palette.success,
            PaletteColor::Text => palette.text,
            PaletteColor::UserMessageBackground => palette.user_message_background,
            PaletteColor::Warning => palette.warning,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::defaults::DARK_TUI_THEME;

    /// The `palette` line of lanes/t18/theme_probe.out: the values in the order of the keys.
    #[test]
    fn the_keys_read_the_originals_values() {
        let palette = theme_to_legacy_palette(&DARK_TUI_THEME);
        let found = LEGACY_PALETTE_KEYS.map(|key| key.of(&palette));
        let expected = include_str!("../../../../lanes/t18/theme_probe.out")
            .lines()
            .find_map(|line| line.strip_prefix("palette\t"))
            .unwrap();
        assert_eq!(serde_json::to_string(&found).unwrap(), expected);
    }
}
