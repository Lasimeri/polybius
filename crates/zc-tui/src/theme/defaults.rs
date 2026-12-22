//! Port of `apps/zcode-cli/packages/tui/src/theme/defaults.ts`: the two built-in themes.
//!
//! `BUILTIN_TUI_THEMES[mode]` is [`builtin_tui_theme`].

use super::types::{TuiThemeMode, TuiThemeTokens};

/// `DEFAULT_TUI_THEME_MODE`.
pub const DEFAULT_TUI_THEME_MODE: TuiThemeMode = TuiThemeMode::Dark;

/// `DARK_TUI_THEME`.
pub const DARK_TUI_THEME: TuiThemeTokens = TuiThemeTokens {
    mode: TuiThemeMode::Dark,
    primary: "#7dd3fc",
    secondary: "#c4b5fd",
    accent: "#7dd3fc",
    error: "#fca5a5",
    warning: "#fbbf24",
    success: "#86efac",
    info: "#93c5fd",
    text: "#e5e7eb",
    text_muted: "#94a3b8",
    selected_list_item_text: "#f8fafc",
    background: "#0f1419",
    background_panel: "#161b22",
    background_element: "#1f2937",
    background_menu: "#161b22",
    background_message_user: "#30363d",
    border: "#3b4450",
    border_active: "#7dd3fc",
    border_subtle: "#26313d",
    diff_added: "#86efac",
    diff_removed: "#fca5a5",
    diff_context: "#e5e7eb",
    diff_hunk_header: "#93c5fd",
    diff_highlight_added: "#bbf7d0",
    diff_highlight_removed: "#fecaca",
    diff_added_bg: "#12351e",
    diff_removed_bg: "#3b1717",
    diff_context_bg: "#0f1419",
    diff_line_number: "#94a3b8",
    diff_added_line_number_bg: "#14532d",
    diff_removed_line_number_bg: "#7f1d1d",
    markdown_text: "#e5e7eb",
    markdown_heading: "#e5e7eb",
    markdown_link: "#7dd3fc",
    markdown_link_text: "#86efac",
    markdown_code: "#86efac",
    markdown_block_quote: "#fbbf24",
    markdown_emph: "#fbbf24",
    markdown_strong: "#e5e7eb",
    markdown_horizontal_rule: "#3b4450",
    markdown_list_item: "#7dd3fc",
    markdown_list_enumeration: "#7dd3fc",
    markdown_image: "#c4b5fd",
    markdown_image_text: "#86efac",
    markdown_code_block: "#86efac",
    syntax_comment: "#94a3b8",
    syntax_keyword: "#7dd3fc",
    syntax_function: "#7dd3fc",
    syntax_variable: "#e5e7eb",
    syntax_string: "#86efac",
    syntax_number: "#fbbf24",
    syntax_type: "#86efac",
    syntax_operator: "#e5e7eb",
    syntax_punctuation: "#e5e7eb",
    thinking_opacity: 0.68,
};

/// `LIGHT_TUI_THEME`.
pub const LIGHT_TUI_THEME: TuiThemeTokens = TuiThemeTokens {
    mode: TuiThemeMode::Light,
    primary: "#0369a1",
    secondary: "#7c3aed",
    accent: "#0369a1",
    error: "#b91c1c",
    warning: "#a16207",
    success: "#15803d",
    info: "#2563eb",
    text: "#111827",
    text_muted: "#64748b",
    selected_list_item_text: "#0f172a",
    background: "#f8fafc",
    background_panel: "#ffffff",
    background_element: "#e2e8f0",
    background_menu: "#ffffff",
    background_message_user: "#e0f2fe",
    border: "#cbd5e1",
    border_active: "#0284c7",
    border_subtle: "#e5e7eb",
    diff_added: "#166534",
    diff_removed: "#991b1b",
    diff_context: "#111827",
    diff_hunk_header: "#1d4ed8",
    diff_highlight_added: "#15803d",
    diff_highlight_removed: "#b91c1c",
    diff_added_bg: "#dcfce7",
    diff_removed_bg: "#fee2e2",
    diff_context_bg: "#f8fafc",
    diff_line_number: "#64748b",
    diff_added_line_number_bg: "#bbf7d0",
    diff_removed_line_number_bg: "#fecaca",
    markdown_text: "#111827",
    markdown_heading: "#111827",
    markdown_link: "#0369a1",
    markdown_link_text: "#15803d",
    markdown_code: "#15803d",
    markdown_block_quote: "#a16207",
    markdown_emph: "#a16207",
    markdown_strong: "#111827",
    markdown_horizontal_rule: "#cbd5e1",
    markdown_list_item: "#0369a1",
    markdown_list_enumeration: "#0369a1",
    markdown_image: "#7c3aed",
    markdown_image_text: "#15803d",
    markdown_code_block: "#15803d",
    syntax_comment: "#64748b",
    syntax_keyword: "#0369a1",
    syntax_function: "#0369a1",
    syntax_variable: "#111827",
    syntax_string: "#15803d",
    syntax_number: "#a16207",
    syntax_type: "#15803d",
    syntax_operator: "#111827",
    syntax_punctuation: "#111827",
    thinking_opacity: 0.72,
};

/// `BUILTIN_TUI_THEMES[mode]`.
pub fn builtin_tui_theme(mode: TuiThemeMode) -> &'static TuiThemeTokens {
    match mode {
        TuiThemeMode::Dark => &DARK_TUI_THEME,
        TuiThemeMode::Light => &LIGHT_TUI_THEME,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::legacy_palette::theme_to_legacy_palette;

    /// The `dark` and `light` lines of lanes/t18/theme_probe.out: every token and the palette.
    #[test]
    fn the_themes_are_the_originals() {
        let lines = include_str!("../../../../lanes/t18/theme_probe.out");
        for (label, theme) in [("dark", &DARK_TUI_THEME), ("light", &LIGHT_TUI_THEME)] {
            let line = lines
                .lines()
                .find_map(|line| line.strip_prefix(&format!("{label}\t")))
                .unwrap();
            assert_eq!(
                serde_json::json!([theme, theme_to_legacy_palette(theme)]).to_string(),
                line,
                "{label}"
            );
            assert_eq!(builtin_tui_theme(theme.mode), theme);
        }
    }
}
