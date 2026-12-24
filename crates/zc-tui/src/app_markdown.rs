//! Port of `apps/zcode-cli/packages/tui/src/app-markdown.tsx`: which element shows a markdown text
//! ([`markdown_text`]).
//!
//! The elements `markdown` and `code` belong to the terminal library `@mbears/opentui-react`,
//! which this workspace replaces: [`MarkdownElement`] says which one is drawn and with what, and
//! [`markdown_text_node`] draws it from the blocks and highlights of `zc_term::markdown_spans`.
//! `detectMarkdownRenderMode` looks for the library's components by name; its default argument, the
//! library's own list, holds both.

use zc_term::cell::Style;
use zc_term::code_spans::code_spans;
use zc_term::markdown_spans::{
    Block, BlockKind, Cell, Highlight, Table, blocks, code_language, highlights, table, unix_breaks,
};
use zc_term::node::{Edges, Node, Size};
use zc_term::wrap::{Line, Span};

use crate::app_components::with_margin_below;
use crate::app_markdown_theme::{SyntaxStyle, TokenStyle, create_markdown_syntax_style};
use crate::app_shiki_diff_view::DEFAULT_TEXT_COLOR;
use crate::theme::active_tui_theme;
use crate::theme::legacy_palette::foreground;

/// The line at the left of a quote.
const QUOTE_BORDER: &str = "\u{2502}";
/// The line of a rule.
const RULE_BORDER: &str = "\u{2500}";

/// `MarkdownRenderMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkdownRenderMode {
    /// `markdown`: the markdown element.
    Markdown,
    /// `code`: the code element, highlighting markdown source.
    Code,
    /// `plain`: the text as it is.
    Plain,
}

impl MarkdownRenderMode {
    /// The original's word.
    pub fn as_str(self) -> &'static str {
        match self {
            MarkdownRenderMode::Markdown => "markdown",
            MarkdownRenderMode::Code => "code",
            MarkdownRenderMode::Plain => "plain",
        }
    }
}

/// The library's components a markdown text can be drawn with (`baseComponents`).
const BASE_COMPONENTS: [&str; 2] = ["code", "markdown"];

/// `MarkdownTextProps`. (`backgroundColor` is declared by the original and never read.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarkdownTextProps<'a> {
    /// `backgroundColor`: has no effect.
    pub background_color: Option<&'a str>,
    /// The markdown source.
    pub content: &'a str,
    /// The colour of text no rule covers; the theme's markdown colour when not given.
    pub foreground_color: Option<&'a str>,
    /// How to draw it; detected when not given.
    pub mode: Option<MarkdownRenderMode>,
    /// More text may follow.
    pub streaming: bool,
}

/// What is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownElement {
    /// `text`: the content in one colour.
    Text {
        /// `style.fg`.
        fg: String,
        /// The text.
        content: String,
    },
    /// `markdown`.
    Markdown {
        /// Marks like `**` are hidden.
        conceal: bool,
        /// The source.
        content: String,
        /// More text may follow.
        streaming: bool,
        /// The colours.
        syntax_style: SyntaxStyle,
    },
    /// `code`.
    Code {
        /// Marks like `**` are hidden.
        conceal: bool,
        /// The source.
        content: String,
        /// Whether text is shown before it is highlighted.
        draw_unstyled_text: bool,
        /// The colour of text no rule covers.
        fg: String,
        /// The language of the source.
        filetype: &'static str,
        /// More text may follow.
        streaming: bool,
        /// The colours.
        syntax_style: SyntaxStyle,
    },
}

/// `detectMarkdownRenderMode`: the best mode the components named in `components` allow (`None`:
/// those of the library).
pub fn detect_markdown_render_mode(components: Option<&[&str]>) -> MarkdownRenderMode {
    let components = components.unwrap_or(&BASE_COMPONENTS);
    if components.contains(&"markdown") {
        return MarkdownRenderMode::Markdown;
    }
    if components.contains(&"code") {
        return MarkdownRenderMode::Code;
    }
    MarkdownRenderMode::Plain
}

/// The `MarkdownText` component.
pub fn markdown_text(props: &MarkdownTextProps<'_>) -> MarkdownElement {
    let theme = active_tui_theme(None);
    let fg = props
        .foreground_color
        .unwrap_or(theme.markdown_text)
        .to_string();
    let content = props.content.to_string();
    if content.is_empty() {
        return MarkdownElement::Text { fg, content };
    }
    let mode = props
        .mode
        .unwrap_or_else(|| detect_markdown_render_mode(None));
    match (mode, create_markdown_syntax_style(theme)) {
        (MarkdownRenderMode::Markdown, Some(syntax_style)) => MarkdownElement::Markdown {
            conceal: true,
            content,
            streaming: props.streaming,
            syntax_style,
        },
        (MarkdownRenderMode::Code, Some(syntax_style)) => MarkdownElement::Code {
            conceal: true,
            content,
            draw_unstyled_text: false,
            fg,
            filetype: "markdown",
            streaming: props.streaming,
            syntax_style,
        },
        _ => MarkdownElement::Text { fg, content },
    }
}

/// The element tree of the text: a column of its blocks.
///
/// The original draws joined text and quotes when its worker has answered; the port has the answer at
/// once, so what is drawn before it (blank rows) has no counterpart. The addresses that the original
/// hangs on the parts of a link for the terminal (`detectLinks`) are not carried: the kernel's cells
/// have no such field.
pub fn markdown_text_node(element: &MarkdownElement) -> Node {
    match element {
        MarkdownElement::Text { fg, content } => Node::label(content.as_str(), foreground(fg)),
        MarkdownElement::Markdown {
            conceal,
            content,
            syntax_style,
            ..
        } => {
            let content = unix_breaks(content);
            let mut blocks = blocks(&content);
            for block in &mut blocks {
                if block.kind == BlockKind::Table {
                    // Every line break behind a table belongs to its source.
                    let behind = &content[block.end..];
                    let breaks = behind.len() - behind.trim_start_matches('\n').len();
                    block.text.push_str(&behind[..breaks]);
                }
            }
            let last = blocks.len().saturating_sub(1);
            let nodes = blocks.iter().enumerate().map(|(at, block)| {
                let node = block_node(&content, block, *conceal, syntax_style);
                // `getInterBlockMargin`: a free row under a block of its own, if another follows.
                if at < last && block.kind != BlockKind::Joined {
                    with_margin_below(node, 1, 0)
                } else {
                    node
                }
            });
            Node::column(nodes.collect())
        }
        MarkdownElement::Code {
            conceal,
            content,
            syntax_style,
            ..
        } => markdown_code_node(&unix_breaks(content), *conceal, syntax_style, None),
    }
}

/// The element of one block of `source` (`createDefaultRenderable`).
fn block_node(source: &str, block: &Block, conceal: bool, syntax_style: &SyntaxStyle) -> Node {
    let line = foreground(
        syntax_style
            .get_style("conceal")
            .and_then(|style| style.foreground)
            .unwrap_or(DEFAULT_TEXT_COLOR),
    );
    match &block.kind {
        BlockKind::Joined => markdown_code_node(&block.text, conceal, syntax_style, None),
        BlockKind::Quote => {
            // `getBlockquoteContent`: a quote without a text holds a blank.
            let text = if block.text.is_empty() {
                " "
            } else {
                &block.text
            };
            let base = syntax_style.get_style("markup.quote");
            let text = markdown_code_node(text, conceal, syntax_style, base);
            let mut beside = Edges::NONE;
            beside.left = 1;
            let border = Node::custom(move |canvas| {
                for y in 0..canvas.rect().h {
                    canvas.put(0, y, QUOTE_BORDER, line);
                }
            });
            Node::row(vec![border.w(1), text.padding(beside).width(Size::Flex(1))])
        }
        BlockKind::Code { info } => match code_language(info) {
            // The marks inside a block of Markdown are shown (`concealCode` is not set).
            Some("markdown") => markdown_code_node(&block.text, false, syntax_style, None),
            Some(language) if !block.text.is_empty() => {
                code_node(&block.text, language, syntax_style)
            }
            _ => Node::label(block.text.as_str(), foreground(DEFAULT_TEXT_COLOR)),
        },
        BlockKind::Rule => {
            let rule = Node::custom(move |canvas| {
                for x in 0..canvas.rect().w {
                    canvas.put(x, 0, RULE_BORDER, line);
                }
            });
            rule.h(1)
        }
        BlockKind::Table => {
            let table = table(source, block);
            if table.rows.is_empty() {
                // Without a row under its head it is shown as its source.
                return markdown_code_node(&block.text, conceal, syntax_style, None);
            }
            table_node(&table, line, syntax_style)
        }
    }
}

/// `buildTableContentCache` and `createTextTableRenderable`: the cells in a grid of lines. A cell of
/// the head takes the style of a heading whole, whatever its pieces are.
fn table_node(table: &Table, line: Style, syntax_style: &SyntaxStyle) -> Node {
    let style = |group: &str| syntax_style.get_style(group);
    let default = style("default").unwrap_or_default();
    let heading = style("markup.heading").unwrap_or(default);
    let cells = |cell: &Cell, head: bool| {
        let spans = cell.pieces.iter().map(|(text, group)| {
            let own = if head { Some(heading) } else { style(group) };
            Span::new(text.as_str(), own.unwrap_or(default).cells())
        });
        Line::new(spans.collect())
    };
    let row = |row: &[Cell], head: bool| row.iter().map(|cell| cells(cell, head)).collect();
    let mut rows: Vec<Vec<Line>> = vec![row(&table.head, true)];
    rows.extend(table.rows.iter().map(|cells| row(cells, false)));
    Node::table(rows, line)
}

/// A code element of another language than Markdown (`createCodeRenderable`): the code, coloured by the
/// scanner of `zc_term::code_spans`.
fn code_node(text: &str, language: &str, syntax_style: &SyntaxStyle) -> Node {
    let spans = code_spans(text, language).unwrap_or_default();
    let highlights: Vec<Highlight> = spans.into_iter().map(Highlight::from).collect();
    let chunks = tree_sitter_to_text_chunks(text, &highlights, syntax_style, false, None);
    Node::text(chunks)
}

/// A code element whose file type is `markdown` (`createMarkdownCodeRenderable`): the source, styled,
/// with its marks hidden when `conceal` is set; code of another language in it has its own colours.
fn markdown_code_node(
    text: &str,
    conceal: bool,
    syntax_style: &SyntaxStyle,
    base: Option<TokenStyle>,
) -> Node {
    let highlights = highlights(text);
    let chunks = tree_sitter_to_text_chunks(text, &highlights, syntax_style, conceal, base);
    Node::text(chunks)
}

/// `treeSitterToTextChunks`: `content` cut at every start and end of a highlight. A piece in a hidden
/// highlight gives what stands in its place, any other one its text in the merged style of the
/// highlights that cover it, those with more dots in their name later. `base` is the style under all.
fn tree_sitter_to_text_chunks(
    content: &str,
    highlights: &[Highlight],
    syntax_style: &SyntaxStyle,
    conceal: bool,
    base: Option<TokenStyle>,
) -> Vec<Span> {
    let default = syntax_style.get_style("default").unwrap_or_default();
    let mut boundaries: Vec<(usize, bool, usize)> = Vec::new();
    for (index, one) in highlights.iter().enumerate() {
        if one.start < one.end {
            boundaries.push((one.start, true, index));
            boundaries.push((one.end, false, index));
        }
    }
    // At one place the ends come first.
    boundaries.sort_by_key(|(offset, starts, _)| (*offset, *starts));
    let mut chunks = Vec::new();
    let mut active: Vec<usize> = Vec::new();
    let mut current = 0;
    for (offset, starts, index) in boundaries {
        if current < offset {
            let text = &content[current..offset];
            let hidden = active
                .iter()
                .map(|index| &highlights[*index])
                .find(|one| conceal && is_hidden(one));
            if let Some(hidden) = hidden {
                let instead = hidden.hidden.unwrap_or_default();
                if !instead.is_empty() {
                    chunks.push(Span::new(instead, default.cells()));
                }
            } else {
                let mut groups: Vec<&str> = active
                    .iter()
                    .map(|index| highlights[*index].group)
                    .collect();
                groups.sort_by_key(|group| group.split('.').count());
                let merged = groups
                    .iter()
                    .filter_map(|group| syntax_style.get_style(group))
                    .fold(base.unwrap_or_default(), TokenStyle::merged);
                let style = if merged == TokenStyle::default() {
                    default
                } else {
                    merged
                };
                chunks.push(Span::new(text, style.cells()));
            }
        }
        current = offset;
        if starts {
            active.push(index);
            continue;
        }
        active.retain(|one| *one != index);
        let (one, rest) = (&highlights[index], &content[offset..]);
        if !conceal {
            continue;
        }
        let blank_too = match one.hidden {
            Some(" ") => true,
            Some("") => one.group == "conceal" && !one.inline,
            _ => false,
        };
        if one.hidden_line && rest.starts_with('\n') || blank_too && rest.starts_with(' ') {
            current = offset + 1;
        }
    }
    if current < content.len() {
        let style = base.unwrap_or(default);
        chunks.push(Span::new(&content[current..], style.cells()));
    }
    chunks
}

/// Whether what a highlight covers is not shown where marks are hidden.
fn is_hidden(one: &Highlight) -> bool {
    one.hidden.is_some() || one.group == "conceal" || one.group.starts_with("conceal.")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_sidebar::tests::record;
    use crate::app_startup::tests::ComparedScreens;
    use crate::app_subagent_view::tests::{transcript_host_node, transcript_messages};
    use crate::app_view::transcript_part_node;

    /// An element as a row writes it: type, props without the style object, whether it has one,
    /// children.
    fn shown(element: &MarkdownElement) -> (Value, Value, Value, Value) {
        match element {
            MarkdownElement::Text { fg, content } => (
                json!("text"),
                json!({"style": {"fg": fg}}),
                json!(false),
                json!([content]),
            ),
            MarkdownElement::Markdown {
                conceal,
                content,
                streaming,
                ..
            } => (
                json!("markdown"),
                json!({"conceal": conceal, "content": content, "streaming": streaming}),
                json!(true),
                json!([]),
            ),
            MarkdownElement::Code {
                conceal,
                content,
                draw_unstyled_text,
                fg,
                filetype,
                streaming,
                ..
            } => (
                json!("code"),
                json!({
                    "conceal": conceal, "content": content,
                    "drawUnstyledText": draw_unstyled_text, "fg": fg, "filetype": filetype,
                    "streaming": streaming,
                }),
                json!(true),
                json!([]),
            ),
        }
    }

    #[test]
    fn the_mode_follows_the_components() {
        // The record: both components, `code` alone, a `markdown` that is no function, none.
        let seen = [&["markdown", "code"][..], &["code"], &[], &[]]
            .map(|names| detect_markdown_render_mode(Some(names)).as_str());
        assert_eq!(json!(seen), record("markdownMode")[0]);
        assert_eq!(
            json!(detect_markdown_render_mode(None).as_str()),
            record("markdownModeHere")[0]
        );
    }

    #[test]
    fn the_element_of_every_mode_is_the_recorded_one() {
        let rows = record("markdownText");
        assert_eq!(rows.len(), 32);
        for row in rows {
            let element = markdown_text(&MarkdownTextProps {
                background_color: None,
                content: row["content"].as_str().unwrap(),
                foreground_color: row["foregroundColor"].as_str(),
                mode: row["mode"].as_str().map(|mode| match mode {
                    "markdown" => MarkdownRenderMode::Markdown,
                    "code" => MarkdownRenderMode::Code,
                    _ => MarkdownRenderMode::Plain,
                }),
                streaming: row["streaming"].as_bool().unwrap_or(false),
            });
            let expected = (
                row["type"].clone(),
                row["props"].clone(),
                row["styled"].clone(),
                row["children"].clone(),
            );
            assert_eq!(shown(&element), expected, "{row}");
        }
    }

    /// Every row and every colour of the screens of lanes/t18/markdown_frames_probe.out after the
    /// worker's answer: `ContentPane` alone, `SubagentView`, and texts cut off while they grow. The
    /// screens before the answer are the original's passing state: counted, not drawn.
    #[test]
    fn texts_with_marks_are_drawn_as_recorded() {
        let mut screens = MarkdownScreens::default();
        let mut passing_in_scripts = 0;
        for line in include_str!("../../../lanes/t18/markdown_frames_probe.out").lines() {
            let (label, case) = line.split_once('\t').unwrap();
            match label {
                "pane" | "cut" => screens.draw("pane", label, case),
                "subagent" => screens.draw(label, label, case),
                "script" => {
                    let case: Value = serde_json::from_str(case).unwrap();
                    let stages = case["stages"].as_array().unwrap().iter();
                    passing_in_scripts += stages
                        .filter(|stage| !stage["name"].as_str().unwrap().ends_with("answered"))
                        .count();
                }
                _ => {}
            }
        }
        assert_eq!(
            (screens.known.counts.0, screens.known.unequal().0),
            (1, 154)
        );
        let compared = &screens.compared;
        let (count, first) = compared.unequal();
        assert_eq!((compared.counts, count), ((243, 243, 28_646), 0), "{first}");
        // Without the past of the box the thumb is the recorded one too.
        assert_eq!(
            (compared.thumbs, compared.thumb_cells, compared.bars),
            (30, 14, 0)
        );
        assert_eq!((screens.passing, passing_in_scripts), (216, 33));
    }

    /// The 84 screens of lanes/t18/code_colors_probe.out: a block of typescript, javascript or zig for
    /// each sample of the scanner, rows and colours.
    #[test]
    fn code_in_three_languages_is_drawn_as_recorded() {
        let mut screens = MarkdownScreens::default();
        for line in include_str!("../../../lanes/t18/code_colors_probe.out").lines() {
            let (label, case) = line.split_once('\t').unwrap();
            if label == "pane" {
                screens.draw(label, label, case);
            }
        }
        // One letter, the `h` of `fn h()`: the scanner gives the group `function` there, the original
        // does not, because its tree holds an error before it (the text is no valid zig).
        let (known, at) = screens.known.unequal();
        assert_eq!((screens.known.counts.0, known), (1, 1), "{at}");
        assert!(
            at.starts_with("pane zig, constants null (100, 17), 6 5 "),
            "{at}"
        );
        let compared = &screens.compared;
        let (count, first) = compared.unequal();
        assert_eq!((compared.counts, count), ((83, 83, 9_333), 0), "{first}");
        assert_eq!((compared.bars, screens.known.bars), (0, 0));
    }

    /// The screens of lanes/t18/markdown_head_probe.out: a table with a head alone is shown as its
    /// source, with every line break behind it.
    #[test]
    fn a_table_with_a_head_alone_is_drawn_as_recorded() {
        let mut screens = MarkdownScreens::default();
        for line in include_str!("../../../lanes/t18/markdown_head_probe.out").lines() {
            let (label, case) = line.split_once('\t').unwrap();
            screens.draw(label, label, case);
        }
        let compared = &screens.compared;
        let (count, first) = compared.unequal();
        assert_eq!((compared.counts, count), ((16, 16, 322), 0), "{first}");
        assert_eq!(compared.bars, 0);
    }

    /// The screens of lanes/t18/markdown_cells_probe.out: every kind of mark in the cells of a table,
    /// and tables of every shape.
    #[test]
    fn tables_with_marks_in_their_cells_are_drawn_as_recorded() {
        let mut screens = MarkdownScreens::default();
        for line in include_str!("../../../lanes/t18/markdown_cells_probe.out").lines() {
            let (label, case) = line.split_once('\t').unwrap();
            screens.draw(label, label, case);
        }
        let compared = &screens.compared;
        let (count, first) = compared.unequal();
        assert_eq!((compared.counts, count), ((82, 82, 18_921), 0), "{first}");
        assert_eq!(compared.bars, 0);
    }

    /// The screens of lanes/t18/markdown_tail_probe.out: a heading in a last line without a line break,
    /// and the lines right behind a table.
    #[test]
    fn the_ends_of_texts_and_tables_are_drawn_as_recorded() {
        let mut screens = MarkdownScreens::default();
        for line in include_str!("../../../lanes/t18/markdown_tail_probe.out").lines() {
            let (label, case) = line.split_once('\t').unwrap();
            screens.draw(label, label, case);
        }
        let compared = &screens.compared;
        let (count, first) = compared.unequal();
        assert_eq!((compared.counts, count), ((27, 27, 2_125), 0), "{first}");
        assert_eq!(compared.bars, 0);
    }

    /// The screens that are not drawn as recorded, by key and size. The first: a table with characters
    /// of two columns in columns of one cell. The original gives such a character two rows and paints
    /// it over the line beside it, so its table is higher. The second: one name in the colour of the
    /// group `function` that the original's parser loses in an error.
    const KNOWN_TO_DIFFER: [(&str, (u16, u16)); 2] = [
        ("long, wide characters", (9, 60)),
        ("zig, constants", (100, 17)),
    ];

    /// What the lines of a record of Markdown screens have shown so far.
    #[derive(Default)]
    struct MarkdownScreens {
        compared: ComparedScreens,
        /// The screens of [`KNOWN_TO_DIFFER`].
        known: ComparedScreens,
        /// The lines whose screen was another one before the worker's answer.
        passing: usize,
    }

    impl MarkdownScreens {
        /// Draws the text of a line in `host` and compares it with the stage after the answer.
        fn draw(&mut self, host: &str, label: &str, case: &str) {
            let case: Value = serde_json::from_str(case).unwrap();
            let (before, after) = (&case["stages"][0], &case["stages"][1]);
            assert_eq!(
                (&before["name"], &after["name"]),
                (&json!("settled"), &json!("answered"))
            );
            self.passing +=
                usize::from(before["rows"] != after["rows"] || before["colors"] != after["colors"]);
            let size = |name: &str| u16::try_from(case[name].as_u64().unwrap()).unwrap();
            let size = (size("width"), size("height"));
            let messages = transcript_messages(host, &case);
            let (thoughts, diffs) = Default::default();
            let node = transcript_host_node(host, &case, &messages, &mut |part| {
                transcript_part_node(part, default_tui_copy(), &thoughts, &diffs)
            });
            let key = case["key"].as_str().unwrap();
            let at = format!("{label} {key} {} {size:?}", case["at"]);
            let known = KNOWN_TO_DIFFER.contains(&(key, size));
            let tally = if known {
                &mut self.known
            } else {
                &mut self.compared
            };
            tally.compare(&at, &node, size, after);
        }
    }
}
