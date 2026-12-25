//! Port of `packages/services/src/terminal/terminalProfileTypes.ts` (32 lines).
//!
//! The font and the colours that were found in the profile of the user's own terminal.
//!
//! Types only, proven by the files that use them.

use serde::{Deserialize, Serialize};

/// Where the font family comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TerminalFontFamilySource {
    /// `"custom"`
    Custom,
    /// `"system"`
    System,
    /// `"fallback"`
    Fallback,
}

/// The colours of a terminal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TerminalThemeProfile {
    /// The background.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<String>,
    /// The cursor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// The text under the cursor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_accent: Option<String>,
    /// The background of a selection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection_background: Option<String>,
    /// The background of a selection without the focus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection_inactive_background: Option<String>,
    /// Black.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub black: Option<String>,
    /// Red.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub red: Option<String>,
    /// Green.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub green: Option<String>,
    /// Yellow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yellow: Option<String>,
    /// Blue.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blue: Option<String>,
    /// Magenta.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub magenta: Option<String>,
    /// Cyan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cyan: Option<String>,
    /// White.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub white: Option<String>,
    /// Bright black.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bright_black: Option<String>,
    /// Bright red.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bright_red: Option<String>,
    /// Bright green.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bright_green: Option<String>,
    /// Bright yellow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bright_yellow: Option<String>,
    /// Bright blue.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bright_blue: Option<String>,
    /// Bright magenta.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bright_magenta: Option<String>,
    /// Bright cyan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bright_cyan: Option<String>,
    /// Bright white.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bright_white: Option<String>,
}

/// What was found in a terminal's profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TerminalDetectedProfile {
    /// The font family.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// The font size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    /// The colours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<TerminalThemeProfile>,
}
