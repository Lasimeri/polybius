//! Port of `apps/zcode-cli/packages/tui/src/theme/types.ts`: the theme's colour tokens and the
//! older, smaller palette the views read.
//!
//! Colours are the original's `#rrggbb` texts; `zc_term::cell::Color::from_hex` reads them.

use serde::Serialize;

pub use zc_contracts::config::index::{
    UiThemeMode as TuiThemeMode, UiThemePreference as TuiThemePreference,
};

/// `TuiThemeTokens`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiThemeTokens {
    pub mode: TuiThemeMode,
    pub primary: &'static str,
    pub secondary: &'static str,
    pub accent: &'static str,
    pub error: &'static str,
    pub warning: &'static str,
    pub success: &'static str,
    pub info: &'static str,
    pub text: &'static str,
    pub text_muted: &'static str,
    pub selected_list_item_text: &'static str,
    pub background: &'static str,
    pub background_panel: &'static str,
    pub background_element: &'static str,
    pub background_menu: &'static str,
    pub background_message_user: &'static str,
    pub border: &'static str,
    pub border_active: &'static str,
    pub border_subtle: &'static str,
    pub diff_added: &'static str,
    pub diff_removed: &'static str,
    pub diff_context: &'static str,
    pub diff_hunk_header: &'static str,
    pub diff_highlight_added: &'static str,
    pub diff_highlight_removed: &'static str,
    pub diff_added_bg: &'static str,
    pub diff_removed_bg: &'static str,
    pub diff_context_bg: &'static str,
    pub diff_line_number: &'static str,
    pub diff_added_line_number_bg: &'static str,
    pub diff_removed_line_number_bg: &'static str,
    pub markdown_text: &'static str,
    pub markdown_heading: &'static str,
    pub markdown_link: &'static str,
    pub markdown_link_text: &'static str,
    pub markdown_code: &'static str,
    pub markdown_block_quote: &'static str,
    pub markdown_emph: &'static str,
    pub markdown_strong: &'static str,
    pub markdown_horizontal_rule: &'static str,
    pub markdown_list_item: &'static str,
    pub markdown_list_enumeration: &'static str,
    pub markdown_image: &'static str,
    pub markdown_image_text: &'static str,
    pub markdown_code_block: &'static str,
    pub syntax_comment: &'static str,
    pub syntax_keyword: &'static str,
    pub syntax_function: &'static str,
    pub syntax_variable: &'static str,
    pub syntax_string: &'static str,
    pub syntax_number: &'static str,
    pub syntax_type: &'static str,
    pub syntax_operator: &'static str,
    pub syntax_punctuation: &'static str,
    pub thinking_opacity: f64,
}

/// `TuiLegacyPalette`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiLegacyPalette {
    pub accent: &'static str,
    pub background: &'static str,
    pub border: &'static str,
    pub danger: &'static str,
    pub muted: &'static str,
    pub panel: &'static str,
    pub panel_alt: &'static str,
    pub success: &'static str,
    pub text: &'static str,
    pub user_message_background: &'static str,
    pub warning: &'static str,
}
