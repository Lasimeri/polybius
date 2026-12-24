//! Port of `apps/zcode-cli/packages/tui/src/app-markdown-theme.ts`: the colours of markdown and of
//! highlighted code, by scope ([`markdown_syntax_rules`]).
//!
//! `ThemeTokenStyle` and `SyntaxStyle` are types of the terminal library `@mbears/opentui-core`,
//! which this workspace replaces: [`ThemeTokenStyle`] is declared here, and [`SyntaxStyle`] holds
//! the rules for the host that draws. `SyntaxStyle.fromTheme` builds a native object and can
//! throw, which gives `undefined`; here nothing can fail and
//! [`create_markdown_syntax_style`] always gives a style. Its `Option` stays, since
//! [`crate::app_markdown`] has an answer for both.

use serde::Serialize;
use zc_term::cell::{Attrs, Style};

use crate::app_shiki_diff_view::DEFAULT_TEXT_COLOR;
use crate::theme::TuiThemeTokens;
use crate::theme::legacy_palette::{background, foreground};

/// `ThemeTokenStyle` of opentui: how the text of some scopes is drawn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThemeTokenStyle {
    /// The scopes (`markup.heading`, `keyword`, ...).
    pub scope: Vec<&'static str>,
    /// Their style.
    pub style: TokenStyle,
}

/// `ThemeTokenStyle["style"]`: what is not given is inherited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct TokenStyle {
    /// The background (`#rrggbb`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<&'static str>,
    /// Bold text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    /// The text colour (`#rrggbb`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<&'static str>,
    /// Slanted text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Underlined text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
}

/// `SyntaxStyle` of opentui, made from a theme's rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxStyle {
    /// The rules, in the theme's order.
    pub rules: Vec<ThemeTokenStyle>,
}

impl SyntaxStyle {
    /// `getStyle`: the style of a highlight's group; of one without a rule, that of its first word.
    pub fn get_style(&self, group: &str) -> Option<TokenStyle> {
        let rule = |name: &str| {
            let mut rules = self.rules.iter().rev();
            rules
                .find(|rule| rule.scope.contains(&name))
                .map(|rule| rule.style)
        };
        rule(group).or_else(|| rule(group.split_once('.')?.0))
    }
}

impl TokenStyle {
    /// This style with what `over` says put over it.
    pub fn merged(self, over: TokenStyle) -> TokenStyle {
        TokenStyle {
            background: over.background.or(self.background),
            bold: over.bold.or(self.bold),
            foreground: over.foreground.or(self.foreground),
            italic: over.italic.or(self.italic),
            underline: over.underline.or(self.underline),
        }
    }

    /// The style of the cells of a text drawn with it.
    pub fn cells(self) -> Style {
        let mut style = foreground(self.foreground.unwrap_or(DEFAULT_TEXT_COLOR));
        if let Some(color) = self.background {
            style = style.patch(background(color));
        }
        let attributes = [
            (self.bold, Attrs::BOLD),
            (self.italic, Attrs::ITALIC),
            (self.underline, Attrs::UNDERLINE),
        ];
        attributes.iter().fold(style, |style, (set, attribute)| {
            if *set == Some(true) {
                style.with_attrs(*attribute)
            } else {
                style
            }
        })
    }
}

/// `markdownSyntaxRules`: the rules of `theme`.
pub fn markdown_syntax_rules(theme: &TuiThemeTokens) -> Vec<ThemeTokenStyle> {
    let foreground = |color: &'static str| TokenStyle {
        foreground: Some(color),
        ..TokenStyle::default()
    };
    let bold = |color: &'static str| TokenStyle {
        bold: Some(true),
        ..foreground(color)
    };
    let italic = |color: &'static str| TokenStyle {
        italic: Some(true),
        ..foreground(color)
    };
    let underline = |color: &'static str| TokenStyle {
        underline: Some(true),
        ..foreground(color)
    };
    vec![
        token(&["default"], foreground(theme.markdown_text)),
        token(
            &[
                "markup.heading",
                "markup.heading.1",
                "markup.heading.2",
                "markup.heading.3",
            ],
            bold(theme.markdown_heading),
        ),
        token(
            &["markup.heading.4", "markup.heading.5", "markup.heading.6"],
            bold(theme.markdown_heading),
        ),
        token(
            &["markup.bold", "markup.strong"],
            bold(theme.markdown_strong),
        ),
        token(&["markup.italic"], italic(theme.markdown_emph)),
        token(&["markup.list"], foreground(theme.markdown_list_item)),
        token(&["markup.quote"], italic(theme.markdown_block_quote)),
        token(
            &["markup.raw", "markup.raw.block"],
            foreground(theme.markdown_code_block),
        ),
        token(
            &["markup.raw.inline"],
            TokenStyle {
                background: Some(theme.background_panel),
                ..foreground(theme.markdown_code)
            },
        ),
        token(
            &["markup.link", "markup.link.url"],
            underline(theme.markdown_link),
        ),
        token(
            &["markup.link.label", "label"],
            underline(theme.markdown_link_text),
        ),
        token(&["conceal"], foreground(theme.text_muted)),
        token(&["comment"], italic(theme.syntax_comment)),
        token(&["string", "symbol"], foreground(theme.syntax_string)),
        token(&["number", "boolean"], foreground(theme.syntax_number)),
        token(&["keyword"], foreground(theme.syntax_keyword)),
        token(
            &["function", "function.call", "function.method.call"],
            foreground(theme.syntax_function),
        ),
        token(&["type", "type.builtin"], foreground(theme.syntax_type)),
        token(&["operator"], foreground(theme.syntax_operator)),
        token(
            &["punctuation", "punctuation.bracket"],
            foreground(theme.syntax_punctuation),
        ),
        token(&["diff.plus"], foreground(theme.diff_added)),
        token(&["diff.minus"], foreground(theme.diff_removed)),
        token(&["diff.delta"], foreground(theme.diff_hunk_header)),
        token(&["error"], foreground(theme.error)),
        token(&["warning"], foreground(theme.warning)),
        token(&["info"], foreground(theme.info)),
    ]
}

/// `createMarkdownSyntaxStyle`: the style of `theme`'s rules.
pub fn create_markdown_syntax_style(theme: &TuiThemeTokens) -> Option<SyntaxStyle> {
    Some(SyntaxStyle {
        rules: markdown_syntax_rules(theme),
    })
}

fn token(scope: &[&'static str], style: TokenStyle) -> ThemeTokenStyle {
    ThemeTokenStyle {
        scope: scope.to_vec(),
        style,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::*;
    use crate::app_sidebar::tests::record;
    use crate::theme::legacy_palette::terminal_color;
    use crate::theme::{DARK_TUI_THEME, LIGHT_TUI_THEME};

    #[test]
    fn the_rules_of_both_themes_are_the_recorded_ones() {
        assert_eq!(
            json!({
                "dark": markdown_syntax_rules(&DARK_TUI_THEME),
                "light": markdown_syntax_rules(&LIGHT_TUI_THEME),
            }),
            record("markdownRules")[0]
        );
    }

    /// The line `style` of lanes/t18/markdown_frames_probe.out: what the original's syntax style
    /// answers for every group its worker gave a text.
    #[test]
    fn every_recorded_group_has_the_recorded_style() {
        let record = include_str!("../../../lanes/t18/markdown_frames_probe.out");
        let line = record.lines().find_map(|line| line.strip_prefix("style\t"));
        let recorded: Value = serde_json::from_str(line.unwrap()).unwrap();
        let syntax_style = create_markdown_syntax_style(&DARK_TUI_THEME).unwrap();
        let color = |hex: &str| {
            let (red, green, blue) = terminal_color(hex).to_rgb().unwrap();
            json!([red, green, blue, 255])
        };
        let (mut styled, mut unequal) = (0, Vec::new());
        let recorded = recorded.as_object().unwrap();
        for (group, expected) in recorded {
            let found = syntax_style.get_style(group).map_or(Value::Null, |style| {
                let mut shown = Map::new();
                let colors = [("fg", style.foreground), ("bg", style.background)];
                shown.extend(
                    colors
                        .into_iter()
                        .filter_map(|(name, hex)| Some((name.to_string(), color(hex?)))),
                );
                let attributes = [
                    ("bold", style.bold),
                    ("italic", style.italic),
                    ("underline", style.underline),
                ];
                shown.extend(
                    attributes
                        .into_iter()
                        .filter_map(|(name, set)| Some((name.to_string(), json!(set?)))),
                );
                Value::Object(shown)
            });
            styled += usize::from(!found.is_null());
            if found != *expected {
                unequal.push(format!("{group}: {found} for {expected}"));
            }
        }
        unequal.truncate(5);
        assert_eq!(unequal, Vec::<String>::new());
        assert_eq!((recorded.len(), styled), (59, 43));
    }
}
