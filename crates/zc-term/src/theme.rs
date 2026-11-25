//! Named style roles and the two built-in themes.
//!
//! Ports the token set of `apps/zcode-cli/packages/tui/src/theme/{types,defaults}.ts`: the same
//! token names (as [`Role`] variants and snake_case role names), the same dark and light values.
//! A token that the TypeScript code uses as a foreground colour is a [`Style`] with that
//! foreground; a background token is a style with that background. Markdown tokens that the
//! TypeScript syntax rules draw bold, italic or underlined carry that attribute here, so a
//! renderer only has to ask for the role. A few composite roles (selection, cursor, scrollbar,
//! code, thinking text) are derived from the tokens when the theme is built.
//!
//! The TypeScript `thinkingOpacity` has no terminal equivalent; it becomes the [`Role::Thinking`]
//! style whose foreground is the text colour blended toward the background by that opacity.

use crate::cell::{Color, Style};

/// Dark or light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    /// The dark default theme.
    Dark,
    /// The light default theme.
    Light,
}

impl ThemeMode {
    /// The mode named `dark` or `light`.
    pub fn parse(name: &str) -> Option<ThemeMode> {
        match name {
            "dark" => Some(ThemeMode::Dark),
            "light" => Some(ThemeMode::Light),
            _ => None,
        }
    }

    /// `"dark"` or `"light"`.
    pub fn name(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        }
    }
}

macro_rules! roles {
    ($($variant:ident),* $(,)?) => {
        /// A named use of colour. The first group are the tokens of the TypeScript theme; the
        /// last group are composites derived from them.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Role {
            $(
                $variant,
            )*
        }

        impl Role {
            /// Every role, in declaration order.
            pub const ALL: &'static [Role] = &[$(Role::$variant),*];
        }
    };
}

roles! {
    Primary, Secondary, Accent, Error, Warning, Success, Info,
    Text, TextMuted, SelectedListItemText,
    Background, BackgroundPanel, BackgroundElement, BackgroundMenu, BackgroundMessageUser,
    Border, BorderActive, BorderSubtle,
    DiffAdded, DiffRemoved, DiffContext, DiffHunkHeader, DiffHighlightAdded, DiffHighlightRemoved,
    DiffAddedBg, DiffRemovedBg, DiffContextBg, DiffLineNumber,
    DiffAddedLineNumberBg, DiffRemovedLineNumberBg,
    MarkdownText, MarkdownHeading, MarkdownLink, MarkdownLinkText, MarkdownCode,
    MarkdownBlockQuote, MarkdownEmph, MarkdownStrong, MarkdownHorizontalRule,
    MarkdownListItem, MarkdownListEnumeration, MarkdownImage, MarkdownImageText,
    MarkdownCodeBlock,
    SyntaxComment, SyntaxKeyword, SyntaxFunction, SyntaxVariable, SyntaxString, SyntaxNumber,
    SyntaxType, SyntaxOperator, SyntaxPunctuation,
    Selection, Cursor, Placeholder, ScrollTrack, ScrollThumb, InlineCode, CodeBlock, Thinking,
}

/// How a token colour becomes a style.
#[derive(Clone, Copy)]
enum Flavor {
    Fg,
    Bg,
    FgBold,
    FgItalic,
    FgUnderline,
}

struct Token {
    role: Role,
    name: &'static str,
    flavor: Flavor,
    dark: u32,
    light: u32,
}

const fn token(role: Role, name: &'static str, flavor: Flavor, dark: u32, light: u32) -> Token {
    Token {
        role,
        name,
        flavor,
        dark,
        light,
    }
}

/// The tokens, in the order of the TypeScript `TuiThemeTokens` type.
static TOKENS: &[Token] = &[
    token(Role::Primary, "primary", Flavor::Fg, 0x7dd3fc, 0x0369a1),
    token(Role::Secondary, "secondary", Flavor::Fg, 0xc4b5fd, 0x7c3aed),
    token(Role::Accent, "accent", Flavor::Fg, 0x7dd3fc, 0x0369a1),
    token(Role::Error, "error", Flavor::Fg, 0xfca5a5, 0xb91c1c),
    token(Role::Warning, "warning", Flavor::Fg, 0xfbbf24, 0xa16207),
    token(Role::Success, "success", Flavor::Fg, 0x86efac, 0x15803d),
    token(Role::Info, "info", Flavor::Fg, 0x93c5fd, 0x2563eb),
    token(Role::Text, "text", Flavor::Fg, 0xe5e7eb, 0x111827),
    token(
        Role::TextMuted,
        "text_muted",
        Flavor::Fg,
        0x94a3b8,
        0x64748b,
    ),
    token(
        Role::SelectedListItemText,
        "selected_list_item_text",
        Flavor::Fg,
        0xf8fafc,
        0x0f172a,
    ),
    token(
        Role::Background,
        "background",
        Flavor::Bg,
        0x0f1419,
        0xf8fafc,
    ),
    token(
        Role::BackgroundPanel,
        "background_panel",
        Flavor::Bg,
        0x161b22,
        0xffffff,
    ),
    token(
        Role::BackgroundElement,
        "background_element",
        Flavor::Bg,
        0x1f2937,
        0xe2e8f0,
    ),
    token(
        Role::BackgroundMenu,
        "background_menu",
        Flavor::Bg,
        0x161b22,
        0xffffff,
    ),
    token(
        Role::BackgroundMessageUser,
        "background_message_user",
        Flavor::Bg,
        0x30363d,
        0xe0f2fe,
    ),
    token(Role::Border, "border", Flavor::Fg, 0x3b4450, 0xcbd5e1),
    token(
        Role::BorderActive,
        "border_active",
        Flavor::Fg,
        0x7dd3fc,
        0x0284c7,
    ),
    token(
        Role::BorderSubtle,
        "border_subtle",
        Flavor::Fg,
        0x26313d,
        0xe5e7eb,
    ),
    token(
        Role::DiffAdded,
        "diff_added",
        Flavor::Fg,
        0x86efac,
        0x166534,
    ),
    token(
        Role::DiffRemoved,
        "diff_removed",
        Flavor::Fg,
        0xfca5a5,
        0x991b1b,
    ),
    token(
        Role::DiffContext,
        "diff_context",
        Flavor::Fg,
        0xe5e7eb,
        0x111827,
    ),
    token(
        Role::DiffHunkHeader,
        "diff_hunk_header",
        Flavor::Fg,
        0x93c5fd,
        0x1d4ed8,
    ),
    token(
        Role::DiffHighlightAdded,
        "diff_highlight_added",
        Flavor::Fg,
        0xbbf7d0,
        0x15803d,
    ),
    token(
        Role::DiffHighlightRemoved,
        "diff_highlight_removed",
        Flavor::Fg,
        0xfecaca,
        0xb91c1c,
    ),
    token(
        Role::DiffAddedBg,
        "diff_added_bg",
        Flavor::Bg,
        0x12351e,
        0xdcfce7,
    ),
    token(
        Role::DiffRemovedBg,
        "diff_removed_bg",
        Flavor::Bg,
        0x3b1717,
        0xfee2e2,
    ),
    token(
        Role::DiffContextBg,
        "diff_context_bg",
        Flavor::Bg,
        0x0f1419,
        0xf8fafc,
    ),
    token(
        Role::DiffLineNumber,
        "diff_line_number",
        Flavor::Fg,
        0x94a3b8,
        0x64748b,
    ),
    token(
        Role::DiffAddedLineNumberBg,
        "diff_added_line_number_bg",
        Flavor::Bg,
        0x14532d,
        0xbbf7d0,
    ),
    token(
        Role::DiffRemovedLineNumberBg,
        "diff_removed_line_number_bg",
        Flavor::Bg,
        0x7f1d1d,
        0xfecaca,
    ),
    token(
        Role::MarkdownText,
        "markdown_text",
        Flavor::Fg,
        0xe5e7eb,
        0x111827,
    ),
    token(
        Role::MarkdownHeading,
        "markdown_heading",
        Flavor::FgBold,
        0xe5e7eb,
        0x111827,
    ),
    token(
        Role::MarkdownLink,
        "markdown_link",
        Flavor::FgUnderline,
        0x7dd3fc,
        0x0369a1,
    ),
    token(
        Role::MarkdownLinkText,
        "markdown_link_text",
        Flavor::FgUnderline,
        0x86efac,
        0x15803d,
    ),
    token(
        Role::MarkdownCode,
        "markdown_code",
        Flavor::Fg,
        0x86efac,
        0x15803d,
    ),
    token(
        Role::MarkdownBlockQuote,
        "markdown_block_quote",
        Flavor::FgItalic,
        0xfbbf24,
        0xa16207,
    ),
    token(
        Role::MarkdownEmph,
        "markdown_emph",
        Flavor::FgItalic,
        0xfbbf24,
        0xa16207,
    ),
    token(
        Role::MarkdownStrong,
        "markdown_strong",
        Flavor::FgBold,
        0xe5e7eb,
        0x111827,
    ),
    token(
        Role::MarkdownHorizontalRule,
        "markdown_horizontal_rule",
        Flavor::Fg,
        0x3b4450,
        0xcbd5e1,
    ),
    token(
        Role::MarkdownListItem,
        "markdown_list_item",
        Flavor::Fg,
        0x7dd3fc,
        0x0369a1,
    ),
    token(
        Role::MarkdownListEnumeration,
        "markdown_list_enumeration",
        Flavor::Fg,
        0x7dd3fc,
        0x0369a1,
    ),
    token(
        Role::MarkdownImage,
        "markdown_image",
        Flavor::Fg,
        0xc4b5fd,
        0x7c3aed,
    ),
    token(
        Role::MarkdownImageText,
        "markdown_image_text",
        Flavor::Fg,
        0x86efac,
        0x15803d,
    ),
    token(
        Role::MarkdownCodeBlock,
        "markdown_code_block",
        Flavor::Fg,
        0x86efac,
        0x15803d,
    ),
    token(
        Role::SyntaxComment,
        "syntax_comment",
        Flavor::FgItalic,
        0x94a3b8,
        0x64748b,
    ),
    token(
        Role::SyntaxKeyword,
        "syntax_keyword",
        Flavor::Fg,
        0x7dd3fc,
        0x0369a1,
    ),
    token(
        Role::SyntaxFunction,
        "syntax_function",
        Flavor::Fg,
        0x7dd3fc,
        0x0369a1,
    ),
    token(
        Role::SyntaxVariable,
        "syntax_variable",
        Flavor::Fg,
        0xe5e7eb,
        0x111827,
    ),
    token(
        Role::SyntaxString,
        "syntax_string",
        Flavor::Fg,
        0x86efac,
        0x15803d,
    ),
    token(
        Role::SyntaxNumber,
        "syntax_number",
        Flavor::Fg,
        0xfbbf24,
        0xa16207,
    ),
    token(
        Role::SyntaxType,
        "syntax_type",
        Flavor::Fg,
        0x86efac,
        0x15803d,
    ),
    token(
        Role::SyntaxOperator,
        "syntax_operator",
        Flavor::Fg,
        0xe5e7eb,
        0x111827,
    ),
    token(
        Role::SyntaxPunctuation,
        "syntax_punctuation",
        Flavor::Fg,
        0xe5e7eb,
        0x111827,
    ),
];

/// Names of the derived roles, in declaration order after the tokens.
static COMPOSITE_NAMES: &[(Role, &str)] = &[
    (Role::Selection, "selection"),
    (Role::Cursor, "cursor"),
    (Role::Placeholder, "placeholder"),
    (Role::ScrollTrack, "scroll_track"),
    (Role::ScrollThumb, "scroll_thumb"),
    (Role::InlineCode, "inline_code"),
    (Role::CodeBlock, "code_block"),
    (Role::Thinking, "thinking"),
];

impl Role {
    /// The snake_case name of the role (`MarkdownCodeBlock` is `markdown_code_block`).
    pub fn name(self) -> &'static str {
        TOKENS
            .iter()
            .find(|token| token.role == self)
            .map(|token| token.name)
            .or_else(|| {
                COMPOSITE_NAMES
                    .iter()
                    .find(|(role, _)| *role == self)
                    .map(|(_, n)| *n)
            })
            .unwrap_or("unknown")
    }

    /// The role with the given snake_case name.
    pub fn from_name(name: &str) -> Option<Role> {
        Role::ALL.iter().copied().find(|role| role.name() == name)
    }

    fn index(self) -> usize {
        Role::ALL.iter().position(|role| *role == self).unwrap_or(0)
    }
}

/// Role names mapped to styles. Cheap enough to clone; build it once and pass `&Theme`.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    mode: ThemeMode,
    thinking_opacity: f32,
    styles: Vec<Style>,
}

fn blend(front: Color, back: Color, opacity: f32) -> Color {
    match (front.to_rgb(), back.to_rgb()) {
        (Some((fr, fg, fb)), Some((br, bg, bb))) => {
            let mix = |a: u8, b: u8| -> u8 {
                let value = f32::from(a) * opacity + f32::from(b) * (1.0 - opacity);
                value.round().clamp(0.0, 255.0) as u8
            };
            Color::rgb(mix(fr, br), mix(fg, bg), mix(fb, bb))
        }
        _ => front,
    }
}

impl Theme {
    /// The dark default theme (`DARK_TUI_THEME`).
    pub fn dark() -> Theme {
        Theme::build(ThemeMode::Dark, 0.68)
    }

    /// The light default theme (`LIGHT_TUI_THEME`).
    pub fn light() -> Theme {
        Theme::build(ThemeMode::Light, 0.72)
    }

    /// The built-in theme of `mode`.
    pub fn for_mode(mode: ThemeMode) -> Theme {
        match mode {
            ThemeMode::Dark => Theme::dark(),
            ThemeMode::Light => Theme::light(),
        }
    }

    fn build(mode: ThemeMode, thinking_opacity: f32) -> Theme {
        let mut styles = vec![Style::new(); Role::ALL.len()];
        for token in TOKENS {
            let hex = if mode == ThemeMode::Dark {
                token.dark
            } else {
                token.light
            };
            let color = Color::from_hex(hex);
            styles[token.role.index()] = match token.flavor {
                Flavor::Fg => Style::new().fg(color),
                Flavor::Bg => Style::new().bg(color),
                Flavor::FgBold => Style::new().fg(color).bold(),
                Flavor::FgItalic => Style::new().fg(color).italic(),
                Flavor::FgUnderline => Style::new().fg(color).underline(),
            };
        }
        let get = |styles: &[Style], role: Role| styles[role.index()];
        let text = get(&styles, Role::Text);
        let panel = get(&styles, Role::BackgroundPanel);
        let element = get(&styles, Role::BackgroundElement);
        let background = get(&styles, Role::Background);
        let muted = get(&styles, Role::TextMuted);
        let selected_text = get(&styles, Role::SelectedListItemText);
        let code = get(&styles, Role::MarkdownCode);
        let code_block = get(&styles, Role::MarkdownCodeBlock);
        styles[Role::Selection.index()] = Style::new().fg(selected_text.fg).bg(element.bg);
        styles[Role::Cursor.index()] = Style::new().reverse();
        styles[Role::Placeholder.index()] = muted;
        styles[Role::ScrollTrack.index()] = Style::new().fg(get(&styles, Role::BorderSubtle).fg);
        styles[Role::ScrollThumb.index()] = Style::new().fg(get(&styles, Role::Border).fg);
        styles[Role::InlineCode.index()] = Style::new().fg(code.fg).bg(panel.bg);
        styles[Role::CodeBlock.index()] = Style::new().fg(code_block.fg).bg(panel.bg);
        styles[Role::Thinking.index()] = Style::new()
            .fg(blend(text.fg, background.bg, thinking_opacity))
            .italic();
        Theme {
            mode,
            thinking_opacity,
            styles,
        }
    }

    /// Dark or light.
    pub fn mode(&self) -> ThemeMode {
        self.mode
    }

    /// The opacity (0 to 1) used for [`Role::Thinking`] text.
    pub fn thinking_opacity(&self) -> f32 {
        self.thinking_opacity
    }

    /// The style of `role`.
    pub fn style(&self, role: Role) -> Style {
        self.styles[role.index()]
    }

    /// The style of the role called `name` (see [`Role::name`]).
    pub fn style_named(&self, name: &str) -> Option<Style> {
        Role::from_name(name).map(|role| self.style(role))
    }

    /// Replaces the style of one role. Composite roles derived from it are not recomputed.
    pub fn set(&mut self, role: Role, style: Style) -> &mut Theme {
        self.styles[role.index()] = style;
        self
    }

    /// `base` with the foreground and background of `role` laid over it.
    pub fn over(&self, base: Style, role: Role) -> Style {
        base.patch(self.style(role))
    }

    /// The border style: the active border colour when `focused`, else the plain border colour.
    pub fn border(&self, focused: bool) -> Style {
        self.style(if focused {
            Role::BorderActive
        } else {
            Role::Border
        })
    }
}

impl Default for Theme {
    fn default() -> Self {
        Theme::dark()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_follow_the_enum_order_and_cover_every_non_composite_role() {
        for (index, token) in TOKENS.iter().enumerate() {
            assert_eq!(token.role.index(), index, "{}", token.name);
        }
        assert_eq!(TOKENS.len() + COMPOSITE_NAMES.len(), Role::ALL.len());
        for (offset, (role, _)) in COMPOSITE_NAMES.iter().enumerate() {
            assert_eq!(role.index(), TOKENS.len() + offset);
        }
    }

    #[test]
    fn role_names_round_trip_and_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for role in Role::ALL {
            let name = role.name();
            assert_ne!(name, "unknown");
            assert!(seen.insert(name), "duplicate {name}");
            assert_eq!(Role::from_name(name), Some(*role));
        }
        assert_eq!(
            Role::from_name("markdown_code_block"),
            Some(Role::MarkdownCodeBlock)
        );
        assert_eq!(Role::from_name("nope"), None);
    }

    #[test]
    fn dark_values_match_the_typescript_tokens() {
        let theme = Theme::dark();
        assert_eq!(
            theme.style(Role::Primary),
            Style::new().fg(Color::from_hex(0x7dd3fc))
        );
        assert_eq!(
            theme.style(Role::Background),
            Style::new().bg(Color::from_hex(0x0f1419))
        );
        assert_eq!(
            theme.style(Role::DiffRemovedLineNumberBg).bg,
            Color::from_hex(0x7f1d1d)
        );
        assert_eq!(
            theme.style(Role::SyntaxPunctuation).fg,
            Color::from_hex(0xe5e7eb)
        );
        assert_eq!(theme.mode(), ThemeMode::Dark);
    }

    #[test]
    fn light_values_match_the_typescript_tokens() {
        let theme = Theme::light();
        assert_eq!(theme.style(Role::Text).fg, Color::from_hex(0x111827));
        assert_eq!(
            theme.style(Role::BackgroundPanel).bg,
            Color::from_hex(0xffffff)
        );
        assert_eq!(
            theme.style(Role::BorderActive).fg,
            Color::from_hex(0x0284c7)
        );
        assert_eq!(
            theme.style(Role::MarkdownBlockQuote).fg,
            Color::from_hex(0xa16207)
        );
        assert_eq!(theme.mode(), ThemeMode::Light);
        assert!((theme.thinking_opacity() - 0.72).abs() < 1e-6);
    }

    #[test]
    fn markdown_tokens_carry_the_attributes_of_the_syntax_rules() {
        let theme = Theme::dark();
        assert_eq!(
            theme.style(Role::MarkdownHeading),
            Style::new().fg(Color::from_hex(0xe5e7eb)).bold()
        );
        assert!(
            theme
                .style(Role::MarkdownEmph)
                .attrs
                .contains(crate::cell::Attrs::ITALIC)
        );
        assert!(
            theme
                .style(Role::MarkdownLink)
                .attrs
                .contains(crate::cell::Attrs::UNDERLINE)
        );
        assert!(
            theme
                .style(Role::MarkdownStrong)
                .attrs
                .contains(crate::cell::Attrs::BOLD)
        );
    }

    #[test]
    fn composites_are_derived_from_tokens() {
        let theme = Theme::dark();
        let selection = theme.style(Role::Selection);
        assert_eq!(selection.fg, Color::from_hex(0xf8fafc));
        assert_eq!(selection.bg, Color::from_hex(0x1f2937));
        assert_eq!(theme.style(Role::InlineCode).bg, Color::from_hex(0x161b22));
        assert_eq!(theme.style(Role::Cursor), Style::new().reverse());
        assert_eq!(theme.style(Role::Placeholder), theme.style(Role::TextMuted));
    }

    #[test]
    fn thinking_blends_the_text_toward_the_background() {
        let theme = Theme::dark();
        let (r, g, b) = theme.style(Role::Thinking).fg.to_rgb().unwrap_or((0, 0, 0));
        // 0xe5e7eb over 0x0f1419 at 0.68
        let expect = |front: f32, back: f32| (front * 0.68 + back * 0.32).round() as u8;
        assert_eq!(
            (r, g, b),
            (
                expect(229.0, 15.0),
                expect(231.0, 20.0),
                expect(235.0, 25.0)
            )
        );
    }

    #[test]
    fn set_replaces_one_role_only() {
        let mut theme = Theme::dark();
        let before = theme.style(Role::Accent);
        theme.set(Role::Error, Style::new().bold());
        assert_eq!(theme.style(Role::Error), Style::new().bold());
        assert_eq!(theme.style(Role::Accent), before);
        assert_eq!(theme.style_named("error"), Some(Style::new().bold()));
    }

    #[test]
    fn mode_names_parse() {
        assert_eq!(ThemeMode::parse("dark"), Some(ThemeMode::Dark));
        assert_eq!(ThemeMode::parse("light"), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::parse("solarized"), None);
        assert_eq!(Theme::for_mode(ThemeMode::Light).mode(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.name(), "light");
    }

    #[test]
    fn border_picks_the_active_colour_when_focused() {
        let theme = Theme::dark();
        assert_eq!(theme.border(true), theme.style(Role::BorderActive));
        assert_eq!(theme.border(false), theme.style(Role::Border));
        let over = theme.over(Style::new().bold(), Role::Primary);
        assert!(over.attrs.contains(crate::cell::Attrs::BOLD));
        assert_eq!(over.fg, Color::from_hex(0x7dd3fc));
    }
}
