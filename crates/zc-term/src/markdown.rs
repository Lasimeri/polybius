//! Markdown to styled terminal rows.
//!
//! Replaces the `markdown` element of the TypeScript renderer (`app-markdown.tsx` with the
//! syntax rules of `app-markdown-theme.ts`: markup is concealed, structure is shown by styles,
//! bullets, quote bars and indentation). The parse is `pulldown-cmark`'s event stream (tables,
//! strikethrough and task lists enabled); [`render`] turns it into [`Line`]s already wrapped to
//! the width, so the result can be put into a text node or painted row by row.
//!
//! * Headings are bold in the heading colour (level 1 also underlined) and carry
//!   [`LineMeta::Heading`]. Emphasis, strong, strikethrough, inline code and links take the styles
//!   of the matching [`Role`]s. A link shows its text in the link-text style followed by
//!   ` (url)` in the link style, unless the text already is the URL.
//! * Lists nest with their own indentation: bullets that change glyph by depth, ordered numbers
//!   counted from the source's start number, task boxes `[ ]` and `[x]`. Block quotes get a
//!   `│ ` bar.
//! * Code blocks keep their text verbatim, one [`Line`] per source row (long rows are broken by
//!   character), with [`LineMeta::Code`] holding the language from the fence so that a
//!   highlighter can restyle the rows later. With a code background the rows are padded to the
//!   block width.
//! * Tables get column widths from their content (shrunk to fit, cells wrapped), a bold header
//!   and a rule below it. Rules are a full-width line of `─`.
//! * Blocks are separated by one blank row; the rows of a tight list are not.
//!
//! Streaming: markdown that arrives in pieces is always renderable. An open code fence renders
//! as a code block to the end of the text; a table without its delimiter row is plain text until
//! the delimiter arrives. [`render_streaming`] additionally closes inline constructs that are
//! still open at the end of the text (an unclosed `**`, `_`, `~~` or backtick) so the text shows
//! styled while it is being typed; [`render`] shows such markers literally, as CommonMark says.

use std::borrow::Cow;

use pulldown_cmark::{
    Alignment, CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd,
};

use crate::cell::{Color, Style};
use crate::theme::{Role, Theme};
use crate::wrap::{
    Line, LineMeta, Span, WrapMode, WrapOptions, truncate_spans, wrap_line, wrap_with,
};

/// Smallest width a table column is shrunk to.
const MIN_COLUMN: usize = 3;
/// Separator between table columns.
const COLUMN_SEPARATOR: &str = " \u{2502} ";
/// Bullet glyphs by list depth.
const BULLETS: [&str; 3] = ["\u{2022} ", "\u{25e6} ", "\u{25aa} "];

/// Renders `markdown` into rows at most `width` columns wide.
pub fn render(markdown: &str, width: usize, theme: &Theme) -> Vec<Line> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    let mut renderer = Renderer::new(width, theme);
    for event in Parser::new_ext(markdown, options) {
        renderer.event(event);
    }
    renderer.finish()
}

/// [`render`] for text that is still arriving: inline constructs left open at the end of the text
/// are closed first (see [`close_open_constructs`]).
pub fn render_streaming(markdown: &str, width: usize, theme: &Theme) -> Vec<Line> {
    render(&close_open_constructs(markdown), width, theme)
}

#[derive(Clone, Copy)]
struct Delimiter {
    ch: char,
    len: usize,
}

fn fence_of(line: &str) -> Option<(char, usize)> {
    let first = line.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let len = line.chars().take_while(|&c| c == first).count();
    if len < 3 {
        return None;
    }
    // A backtick fence's info string may not contain a backtick.
    if first == '`' && line[len..].contains('`') {
        return None;
    }
    Some((first, len))
}

fn is_block_starter(line: &str) -> bool {
    let stripped = line.trim_start();
    let mut chars = stripped.chars();
    match chars.next() {
        None => true,
        Some('#') | Some('>') | Some('|') => true,
        Some('-') | Some('+') | Some('*') => chars.next().is_none_or(char::is_whitespace),
        Some(c) if c.is_ascii_digit() => {
            let rest = stripped.trim_start_matches(|d: char| d.is_ascii_digit());
            rest.starts_with(". ") || rest.starts_with(") ")
        }
        Some(_) => false,
    }
}

/// Appends the closing delimiters for inline code spans and emphasis that are still open at the
/// end of `markdown` (only the last paragraph is looked at; inside an open code fence nothing is
/// changed). Text that ends in whitespace loses that whitespace when something is appended,
/// because a delimiter after whitespace could not close anything.
pub fn close_open_constructs(markdown: &str) -> Cow<'_, str> {
    // Find where the last block starts, skipping fenced code.
    let mut fence: Option<(char, usize)> = None;
    let mut block_start = 0usize;
    let mut offset = 0usize;
    for line in markdown.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let stripped = body.trim_start_matches(' ');
        let indent = body.len() - stripped.len();
        let end = offset + line.len();
        match fence {
            Some((ch, len)) => {
                let closing = indent < 4
                    && fence_of(stripped).is_some_and(|(c, l)| c == ch && l >= len)
                    && stripped.trim_start_matches(ch).trim().is_empty();
                if closing {
                    fence = None;
                }
                block_start = end;
            }
            None => {
                if indent < 4
                    && let Some(opened) = fence_of(stripped)
                {
                    fence = Some(opened);
                    block_start = end;
                } else if body.trim().is_empty() {
                    block_start = end;
                }
            }
        }
        offset = end;
    }
    if fence.is_some() {
        return Cow::Borrowed(markdown);
    }
    // The region is the last line plus the earlier lines of the same paragraph.
    let tail = &markdown[block_start..];
    let lines: Vec<&str> = tail.split_inclusive('\n').collect();
    let mut first = lines.len();
    while first > 0 {
        first -= 1;
        if is_block_starter(lines[first]) {
            break;
        }
    }
    let region_start: usize = lines[..first].iter().map(|l| l.len()).sum();
    let region = &tail[region_start..];
    let (code_run, stack) = scan_open(region);
    if code_run.is_none() && stack.is_empty() {
        return Cow::Borrowed(markdown);
    }
    let mut out = markdown.trim_end().to_string();
    if let Some(run) = code_run {
        out.push_str(&"`".repeat(run));
    }
    for delimiter in stack.iter().rev() {
        out.push_str(&delimiter.ch.to_string().repeat(delimiter.len));
    }
    Cow::Owned(out)
}

/// The backtick run of an unterminated code span and the emphasis delimiters left open.
fn scan_open(region: &str) -> (Option<usize>, Vec<Delimiter>) {
    let chars: Vec<char> = region.chars().collect();
    let run_len = |at: usize, ch: char| chars[at..].iter().take_while(|&&c| c == ch).count();
    let mut stack: Vec<Delimiter> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => i += 2,
            '`' => {
                let run = run_len(i, '`');
                let mut j = i + run;
                let mut closed = None;
                while j < chars.len() {
                    if chars[j] == '`' {
                        let other = run_len(j, '`');
                        if other == run {
                            closed = Some(j + other);
                            break;
                        }
                        j += other;
                    } else {
                        j += 1;
                    }
                }
                match closed {
                    Some(next) => i = next,
                    None => return (Some(run), stack),
                }
            }
            '*' | '_' | '~' => {
                let run = run_len(i, c);
                let before = if i == 0 { None } else { Some(chars[i - 1]) };
                let after = chars.get(i + run).copied();
                let left = after.is_some_and(|a| !a.is_whitespace());
                let right = before.is_some_and(|b| !b.is_whitespace());
                let (can_open, can_close) = if c == '_' {
                    (
                        left && !before.is_some_and(char::is_alphanumeric),
                        right && !after.is_some_and(char::is_alphanumeric),
                    )
                } else {
                    (left, right)
                };
                let usable = c != '~' || run <= 2;
                if usable {
                    if can_close && let Some(pos) = stack.iter().rposition(|d| d.ch == c) {
                        stack.truncate(pos);
                    } else if can_open {
                        stack.push(Delimiter {
                            ch: c,
                            len: run.min(3),
                        });
                    }
                }
                i += run;
            }
            _ => i += 1,
        }
    }
    (None, stack)
}

enum Container {
    Quote,
    /// A list item: the marker for its first row, the indent of the following rows, whether the
    /// marker is spent, and whether the item holds paragraphs (a loose item).
    Item {
        marker: Vec<Span>,
        indent: usize,
        used: bool,
        loose: bool,
    },
}

struct LinkState {
    url: String,
    from: usize,
    show_url: bool,
}

struct CodeState {
    lang: Option<String>,
    text: String,
}

struct TableState {
    aligns: Vec<Alignment>,
    rows: Vec<Vec<Vec<Span>>>,
    head_rows: usize,
    row: Vec<Vec<Span>>,
}

struct Renderer<'t> {
    theme: &'t Theme,
    width: usize,
    lines: Vec<Line>,
    inline: Vec<Span>,
    styles: Vec<Style>,
    containers: Vec<Container>,
    lists: Vec<Option<u64>>,
    links: Vec<LinkState>,
    images: Vec<String>,
    code: Option<CodeState>,
    table: Option<TableState>,
    heading: Option<u8>,
    gap: bool,
}

fn spaces(n: usize) -> Span {
    Span::plain(" ".repeat(n))
}

fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(Span::width).sum()
}

impl<'t> Renderer<'t> {
    fn new(width: usize, theme: &'t Theme) -> Self {
        Renderer {
            theme,
            width: width.max(1),
            lines: Vec::new(),
            inline: Vec::new(),
            styles: vec![theme.style(Role::MarkdownText)],
            containers: Vec::new(),
            lists: Vec::new(),
            links: Vec::new(),
            images: Vec::new(),
            code: None,
            table: None,
            heading: None,
            gap: false,
        }
    }

    fn finish(mut self) -> Vec<Line> {
        self.flush_inline(LineMeta::Text);
        if self.code.is_some() {
            self.end_code();
        }
        if self.table.is_some() {
            self.end_table();
        }
        self.lines
    }

    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or_default()
    }

    fn role(&self, role: Role) -> Style {
        self.theme.style(role)
    }

    fn push_style(&mut self, over: Style) {
        let next = self.style().patch(over);
        self.styles.push(next);
    }

    fn pop_style(&mut self) {
        if self.styles.len() > 1 {
            self.styles.pop();
        }
    }

    fn in_quote(&self) -> bool {
        self.containers
            .iter()
            .any(|c| matches!(c, Container::Quote))
    }

    fn prefix_width(&self) -> usize {
        self.containers
            .iter()
            .map(|c| match c {
                Container::Quote => 2,
                Container::Item { indent, .. } => *indent,
            })
            .sum()
    }

    fn avail(&self) -> usize {
        self.width.saturating_sub(self.prefix_width()).max(1)
    }

    fn quote_bar(&self) -> Style {
        Style::new().fg(self.role(Role::MarkdownBlockQuote).fg)
    }

    /// The prefix of the next row; the first row of an item takes its marker.
    fn prefix_spans(&mut self) -> Vec<Span> {
        let bar = self.quote_bar();
        let mut out = Vec::new();
        for container in &mut self.containers {
            match container {
                Container::Quote => out.push(Span::new("\u{2502} ", bar)),
                Container::Item {
                    marker,
                    indent,
                    used,
                    ..
                } => {
                    if *used {
                        out.push(spaces(*indent));
                    } else {
                        out.extend(marker.iter().cloned());
                        *used = true;
                    }
                }
            }
        }
        out
    }

    /// The prefix of a blank separator row: bars of the quotes, no markers, no trailing blanks.
    fn blank_prefix(&self) -> Vec<Span> {
        let bar = self.quote_bar();
        let mut out: Vec<Span> = Vec::new();
        for container in &self.containers {
            match container {
                Container::Quote => out.push(Span::new("\u{2502} ", bar)),
                Container::Item { indent, .. } => out.push(spaces(*indent)),
            }
        }
        while let Some(last) = out.last_mut() {
            let kept = last.text.trim_end().len();
            if kept == 0 {
                out.pop();
            } else {
                last.text.truncate(kept);
                break;
            }
        }
        out
    }

    fn materialize_gap(&mut self) {
        if self.gap {
            self.gap = false;
            if !self.lines.is_empty() {
                let meta = if self.in_quote() {
                    LineMeta::Quote
                } else {
                    LineMeta::Text
                };
                let prefix = self.blank_prefix();
                self.lines.push(Line::with_meta(prefix, meta));
            }
        }
    }

    fn emit(&mut self, spans: Vec<Span>, meta: LineMeta) {
        let mut row = self.prefix_spans();
        row.extend(spans);
        self.lines.push(Line::with_meta(row, meta));
    }

    fn push_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let style = self.style();
        self.inline.push(Span::new(text, style));
    }

    fn push_span(&mut self, text: &str, style: Style) {
        if !text.is_empty() {
            self.inline.push(Span::new(text, style));
        }
    }

    fn wrap_options() -> WrapOptions {
        WrapOptions {
            mode: WrapMode::Word,
            tab_width: 4,
            trim_wrapped: true,
        }
    }

    fn flush_inline(&mut self, meta: LineMeta) {
        if self.inline.is_empty() {
            return;
        }
        let mut spans = std::mem::take(&mut self.inline);
        if let Some(last) = spans.last_mut() {
            let trimmed = last.text.trim_end_matches('\n').len();
            last.text.truncate(trimmed);
        }
        let meta = match meta {
            LineMeta::Text if self.in_quote() => LineMeta::Quote,
            other => other,
        };
        let rows = wrap_line(
            &Line::with_meta(spans, meta),
            self.avail(),
            &Self::wrap_options(),
        );
        self.materialize_gap();
        for row in rows {
            self.emit(row.spans, row.meta);
        }
    }

    /// Ends the text of the enclosing block before a nested block starts, and pays the pending
    /// blank row at the outer level.
    fn begin_container(&mut self) {
        self.flush_inline(LineMeta::Text);
        self.materialize_gap();
    }

    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => {
                if let Some(code) = &mut self.code {
                    code.text.push_str(&text);
                } else {
                    self.push_text(&text);
                }
            }
            Event::Code(text) => {
                let style = self.style().patch(self.role(Role::InlineCode));
                self.push_span(&text, style);
            }
            Event::InlineHtml(text) | Event::Html(text) => {
                let style = self.style().patch(self.role(Role::TextMuted));
                self.push_span(text.trim_end_matches('\n'), style);
            }
            Event::SoftBreak => self.push_text(" "),
            Event::HardBreak => self.push_text("\n"),
            Event::Rule => {
                self.begin_container();
                let style = self.role(Role::MarkdownHorizontalRule);
                let rule = "\u{2500}".repeat(self.avail());
                self.emit(vec![Span::new(rule, style)], LineMeta::Rule);
                self.gap = true;
            }
            Event::TaskListMarker(checked) => self.task_marker(checked),
            Event::FootnoteReference(label) => {
                let style = self.style().patch(self.role(Role::TextMuted));
                self.push_span(&format!("[{label}]"), style);
            }
            Event::InlineMath(text) | Event::DisplayMath(text) => self.push_text(&text),
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => {
                self.flush_inline(LineMeta::Text);
                if let Some(Container::Item { loose, .. }) = self.containers.last_mut() {
                    *loose = true;
                }
            }
            Tag::Heading { level, .. } => {
                self.flush_inline(LineMeta::Text);
                let mut style = self.role(Role::MarkdownHeading);
                if level == HeadingLevel::H1 {
                    style = style.underline();
                }
                self.push_style(style);
                self.heading = Some(level as u8);
            }
            Tag::BlockQuote(_) => {
                self.begin_container();
                self.containers.push(Container::Quote);
                let style = self.role(Role::MarkdownBlockQuote);
                self.push_style(style);
            }
            Tag::CodeBlock(kind) => {
                self.begin_container();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().map(str::to_string)
                    }
                    CodeBlockKind::Indented => None,
                };
                self.code = Some(CodeState {
                    lang,
                    text: String::new(),
                });
            }
            Tag::HtmlBlock => self.begin_container(),
            Tag::List(start) => {
                self.flush_inline(LineMeta::Text);
                self.lists.push(start);
            }
            Tag::Item => {
                self.begin_container();
                self.start_item();
            }
            Tag::Table(aligns) => {
                self.begin_container();
                self.table = Some(TableState {
                    aligns,
                    rows: Vec::new(),
                    head_rows: 0,
                    row: Vec::new(),
                });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    table.row = Vec::new();
                }
            }
            Tag::TableCell => self.inline.clear(),
            Tag::Emphasis => {
                let style = self.role(Role::MarkdownEmph);
                self.push_style(style);
            }
            Tag::Strong => {
                let style = self.role(Role::MarkdownStrong);
                self.push_style(style);
            }
            Tag::Strikethrough => self.push_style(Style::new().strike()),
            Tag::Superscript | Tag::Subscript => {}
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => {
                let show_url = !matches!(link_type, LinkType::Email) && !dest_url.is_empty();
                self.links.push(LinkState {
                    url: dest_url.to_string(),
                    from: self.inline.len(),
                    show_url,
                });
                let style = self.role(Role::MarkdownLinkText);
                self.push_style(style);
            }
            Tag::Image { dest_url, .. } => {
                let style = self.role(Role::MarkdownImage);
                self.push_span("[image: ", style);
                self.images.push(dest_url.to_string());
                let text = self.role(Role::MarkdownImageText);
                self.push_style(text);
            }
            Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::MetadataBlock(_) => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => {
                self.flush_inline(LineMeta::Text);
                self.gap = true;
            }
            TagEnd::Heading(_) => {
                let level = self.heading.take().unwrap_or(1);
                self.flush_inline(LineMeta::Heading(level));
                self.pop_style();
                self.gap = true;
            }
            TagEnd::BlockQuote(_) => {
                self.flush_inline(LineMeta::Text);
                self.containers.pop();
                self.pop_style();
                self.gap = true;
            }
            TagEnd::CodeBlock => self.end_code(),
            TagEnd::HtmlBlock => {
                self.flush_inline(LineMeta::Text);
                self.gap = true;
            }
            TagEnd::List(_) => {
                self.flush_inline(LineMeta::Text);
                self.lists.pop();
                // A list nested in an item leaves the blank row (if any) to that item's end.
                if !matches!(self.containers.last(), Some(Container::Item { .. })) {
                    self.gap = true;
                }
            }
            TagEnd::Item => {
                self.flush_inline(LineMeta::Text);
                if let Some(Container::Item { loose, .. }) = self.containers.pop() {
                    self.gap = self.gap || loose;
                }
            }
            TagEnd::Table => self.end_table(),
            TagEnd::TableHead => {
                if let Some(table) = &mut self.table {
                    let row = std::mem::take(&mut table.row);
                    table.rows.push(row);
                    table.head_rows = table.rows.len();
                }
            }
            TagEnd::TableRow => {
                if let Some(table) = &mut self.table {
                    let row = std::mem::take(&mut table.row);
                    table.rows.push(row);
                }
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.inline);
                if let Some(table) = &mut self.table {
                    table.row.push(cell);
                }
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => self.pop_style(),
            TagEnd::Superscript | TagEnd::Subscript => {}
            TagEnd::Link => self.end_link(),
            TagEnd::Image => {
                self.pop_style();
                let style = self.role(Role::MarkdownImage);
                self.push_span("]", style);
                if let Some(url) = self.images.pop()
                    && !url.is_empty()
                {
                    let muted = self.role(Role::TextMuted);
                    self.push_span(&format!(" ({url})"), muted);
                }
            }
            TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::MetadataBlock(_) => {}
        }
    }

    fn start_item(&mut self) {
        let depth = self.lists.len().saturating_sub(1);
        let (text, style) = match self.lists.last_mut() {
            Some(Some(number)) => {
                let marker = format!("{number}. ");
                *number += 1;
                (marker, self.theme.style(Role::MarkdownListEnumeration))
            }
            _ => (
                BULLETS[depth.min(BULLETS.len() - 1)].to_string(),
                self.theme.style(Role::MarkdownListItem),
            ),
        };
        let indent = Span::new(&text, style).width();
        self.containers.push(Container::Item {
            marker: vec![Span::new(text, style)],
            indent,
            used: false,
            loose: false,
        });
    }

    fn task_marker(&mut self, checked: bool) {
        let style = self.role(Role::MarkdownListItem);
        let text = if checked { "[x] " } else { "[ ] " };
        if let Some(Container::Item { marker, indent, .. }) = self.containers.last_mut() {
            *marker = vec![Span::new(text, style)];
            *indent = text.len();
        }
    }

    fn end_link(&mut self) {
        self.pop_style();
        let Some(link) = self.links.pop() else {
            return;
        };
        if !link.show_url {
            return;
        }
        let label: String = self.inline[link.from.min(self.inline.len())..]
            .iter()
            .map(|span| span.text.as_str())
            .collect();
        let bare = label == link.url || label.is_empty() && link.url.is_empty();
        if !bare {
            let style = self.role(Role::MarkdownLink);
            self.push_span(&format!(" ({})", link.url), style);
        }
    }

    fn end_code(&mut self) {
        let Some(code) = self.code.take() else {
            return;
        };
        self.materialize_gap();
        let style = self.role(Role::CodeBlock);
        let padded = style.bg != Color::Default;
        let avail = self.avail();
        let inner = if padded {
            avail.saturating_sub(1).max(1)
        } else {
            avail
        };
        let opts = WrapOptions {
            mode: WrapMode::Char,
            tab_width: 4,
            trim_wrapped: false,
        };
        let mut text = code.text;
        if text.ends_with('\n') {
            text.pop();
        }
        let meta = LineMeta::Code { lang: code.lang };
        for source in text.split('\n') {
            for row in wrap_with(&[Span::new(source, style)], inner, &opts) {
                let mut spans = row.spans;
                if padded {
                    let used = spans_width(&spans);
                    spans.insert(0, Span::new(" ", style));
                    spans.push(Span::new(" ".repeat(inner.saturating_sub(used)), style));
                }
                self.emit(spans, meta.clone());
            }
        }
        self.gap = true;
    }

    fn end_table(&mut self) {
        let Some(table) = self.table.take() else {
            return;
        };
        self.materialize_gap();
        let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        let avail = self.avail();
        let separators = 3 * (columns - 1);
        let mut widths: Vec<usize> = (0..columns)
            .map(|c| {
                table
                    .rows
                    .iter()
                    .filter_map(|row| row.get(c))
                    .map(|cell| spans_width(cell))
                    .max()
                    .unwrap_or(0)
                    .max(1)
            })
            .collect();
        while widths.iter().sum::<usize>() + separators > avail {
            let mut widest = 0;
            for (index, &width) in widths.iter().enumerate() {
                if width > widths[widest] {
                    widest = index;
                }
            }
            if widths[widest] <= MIN_COLUMN {
                break;
            }
            widths[widest] -= 1;
        }
        let rule = self.role(Role::MarkdownHorizontalRule);
        let opts = Self::wrap_options();
        for (r, row) in table.rows.iter().enumerate() {
            let header = r < table.head_rows;
            let cells: Vec<Vec<Line>> = (0..columns)
                .map(|c| {
                    let mut spans = row.get(c).cloned().unwrap_or_default();
                    if header {
                        for span in &mut spans {
                            span.style = span.style.patch(Style::new().bold());
                        }
                    }
                    wrap_with(&spans, widths[c], &opts)
                })
                .collect();
            let height = cells.iter().map(Vec::len).max().unwrap_or(1);
            for h in 0..height {
                let mut spans: Vec<Span> = Vec::new();
                for (c, cell) in cells.iter().enumerate() {
                    if c > 0 {
                        spans.push(Span::new(COLUMN_SEPARATOR, rule));
                    }
                    let line = cell.get(h);
                    let used = line.map_or(0, Line::width);
                    let pad = widths[c].saturating_sub(used);
                    let (left, right) = match table.aligns.get(c) {
                        Some(Alignment::Center) => (pad / 2, pad - pad / 2),
                        Some(Alignment::Right) => (pad, 0),
                        _ => (0, pad),
                    };
                    if left > 0 {
                        spans.push(spaces(left));
                    }
                    if let Some(line) = line {
                        spans.extend(line.spans.iter().cloned());
                    }
                    if right > 0 && c + 1 < columns {
                        spans.push(spaces(right));
                    }
                }
                self.emit(truncate_spans(&spans, avail), LineMeta::Table);
            }
            if header && r + 1 == table.head_rows {
                let line: Vec<String> = widths.iter().map(|w| "\u{2500}".repeat(*w)).collect();
                let text = line.join("\u{2500}\u{253c}\u{2500}");
                self.emit(
                    truncate_spans(&[Span::new(text, rule)], avail),
                    LineMeta::Table,
                );
            }
        }
        self.gap = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::Attrs;

    fn theme() -> Theme {
        Theme::dark()
    }

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(Line::text).collect()
    }

    fn md(source: &str, width: usize) -> Vec<String> {
        text(&render(source, width, &theme()))
    }

    fn style_of(line: &Line, needle: &str) -> Option<Style> {
        line.spans
            .iter()
            .find(|span| span.text.contains(needle))
            .map(|span| span.style)
    }

    #[test]
    fn empty_and_blank_input_render_nothing() {
        assert!(render("", 20, &theme()).is_empty());
        assert!(render("\n\n  \n", 20, &theme()).is_empty());
    }

    #[test]
    fn paragraphs_wrap_and_are_separated_by_one_blank_row() {
        assert_eq!(
            md("one two three four\n\nsecond paragraph", 10),
            vec!["one two", "three four", "", "second", "paragraph"]
        );
    }

    #[test]
    fn soft_breaks_reflow_and_hard_breaks_split() {
        assert_eq!(md("alpha\nbeta", 40), vec!["alpha beta"]);
        assert_eq!(md("alpha  \nbeta", 40), vec!["alpha", "beta"]);
        assert_eq!(md("alpha\\\nbeta", 40), vec!["alpha", "beta"]);
    }

    #[test]
    fn headings_are_styled_and_tagged() {
        let t = theme();
        let lines = render("# Title\n\n## Sub\n\ntext", 40, &t);
        assert_eq!(text(&lines), vec!["Title", "", "Sub", "", "text"]);
        assert_eq!(lines[0].meta, LineMeta::Heading(1));
        assert_eq!(lines[2].meta, LineMeta::Heading(2));
        assert_eq!(lines[4].meta, LineMeta::Text);
        let h1 = lines[0].spans[0].style;
        assert!(h1.attrs.contains(Attrs::BOLD) && h1.attrs.contains(Attrs::UNDERLINE));
        let h2 = lines[2].spans[0].style;
        assert!(h2.attrs.contains(Attrs::BOLD) && !h2.attrs.contains(Attrs::UNDERLINE));
        assert_eq!(h2.fg, t.style(Role::MarkdownHeading).fg);
    }

    #[test]
    fn inline_styles() {
        let t = theme();
        let lines = render("a *em* **strong** ~~gone~~ `code` b", 60, &t);
        assert_eq!(text(&lines), vec!["a em strong gone code b"]);
        let line = &lines[0];
        assert!(style_of(line, "em").is_some_and(|s| s.attrs.contains(Attrs::ITALIC)));
        assert!(style_of(line, "strong").is_some_and(|s| s.attrs.contains(Attrs::BOLD)));
        assert!(style_of(line, "gone").is_some_and(|s| s.attrs.contains(Attrs::STRIKE)));
        let code = style_of(line, "code").unwrap_or_default();
        assert_eq!(code.bg, t.style(Role::InlineCode).bg);
        assert_eq!(
            style_of(line, "a ").map(|s| s.fg),
            Some(t.style(Role::MarkdownText).fg)
        );
    }

    #[test]
    fn nested_emphasis_combines_styles() {
        let lines = render("**bold and *both***", 60, &theme());
        let both = style_of(&lines[0], "both").unwrap_or_default();
        assert!(both.attrs.contains(Attrs::BOLD) && both.attrs.contains(Attrs::ITALIC));
    }

    #[test]
    fn links_show_text_and_url() {
        let t = theme();
        let lines = render("see [the docs](https://example.com/a) now", 80, &t);
        assert_eq!(
            text(&lines),
            vec!["see the docs (https://example.com/a) now"]
        );
        let label = style_of(&lines[0], "the docs").unwrap_or_default();
        assert_eq!(label.fg, t.style(Role::MarkdownLinkText).fg);
        assert!(label.attrs.contains(Attrs::UNDERLINE));
        let url = style_of(&lines[0], "https://").unwrap_or_default();
        assert_eq!(url.fg, t.style(Role::MarkdownLink).fg);
        assert_eq!(md("<https://example.com>", 80), vec!["https://example.com"]);
        assert_eq!(md("[https://a.b](https://a.b)", 80), vec!["https://a.b"]);
        assert_eq!(md("<me@example.com>", 80), vec!["me@example.com"]);
    }

    #[test]
    fn images_show_alt_text_and_url() {
        assert_eq!(
            md("![a cat](cat.png)", 80),
            vec!["[image: a cat] (cat.png)"]
        );
    }

    #[test]
    fn bullet_lists_nest_with_indentation() {
        let source = "- one\n- two\n  - nested a\n  - nested b\n    - deeper\n- three";
        assert_eq!(
            md(source, 40),
            vec![
                "\u{2022} one",
                "\u{2022} two",
                "  \u{25e6} nested a",
                "  \u{25e6} nested b",
                "    \u{25aa} deeper",
                "\u{2022} three"
            ]
        );
    }

    #[test]
    fn ordered_lists_keep_their_start_number() {
        assert_eq!(md("3. c\n4. d\n5. e", 40), vec!["3. c", "4. d", "5. e"]);
        assert_eq!(
            md("1. a\n2. b\n   - x", 40),
            vec!["1. a", "2. b", "   \u{25e6} x"]
        );
    }

    #[test]
    fn long_items_wrap_under_their_marker() {
        assert_eq!(
            md("- alpha beta gamma delta", 12),
            vec!["\u{2022} alpha beta", "  gamma", "  delta"]
        );
        assert_eq!(
            md("10. alpha beta gamma", 12),
            vec!["10. alpha", "    beta", "    gamma"]
        );
    }

    #[test]
    fn loose_lists_get_blank_rows_between_items() {
        assert_eq!(md("- a\n\n- b", 40), vec!["\u{2022} a", "", "\u{2022} b"]);
    }

    #[test]
    fn task_lists_show_boxes() {
        assert_eq!(
            md("- [x] done\n- [ ] todo", 40),
            vec!["[x] done", "[ ] todo"]
        );
    }

    #[test]
    fn list_after_a_paragraph_is_separated() {
        assert_eq!(
            md("intro\n\n- a\n- b\n\nafter", 40),
            vec!["intro", "", "\u{2022} a", "\u{2022} b", "", "after"]
        );
    }

    #[test]
    fn block_quotes_get_a_bar_and_a_style() {
        let t = theme();
        let lines = render("> quoted text\n>\n> second\n\nafter", 40, &t);
        assert_eq!(
            text(&lines),
            vec![
                "\u{2502} quoted text",
                "\u{2502}",
                "\u{2502} second",
                "",
                "after"
            ]
        );
        assert_eq!(lines[0].meta, LineMeta::Quote);
        let quoted = style_of(&lines[0], "quoted").unwrap_or_default();
        assert!(quoted.attrs.contains(Attrs::ITALIC));
        assert_eq!(quoted.fg, t.style(Role::MarkdownBlockQuote).fg);
        assert_eq!(lines[4].meta, LineMeta::Text);
        assert_eq!(
            md("> a\n> > b", 40),
            vec!["\u{2502} a", "\u{2502}", "\u{2502} \u{2502} b"]
        );
    }

    #[test]
    fn quote_wraps_under_its_bar_and_lists_inside_quotes() {
        assert_eq!(
            md("> aaa bbb ccc", 9),
            vec!["\u{2502} aaa bbb", "\u{2502} ccc"]
        );
        assert_eq!(
            md("> - x\n> - y", 20),
            vec!["\u{2502} \u{2022} x", "\u{2502} \u{2022} y"]
        );
    }

    #[test]
    fn fenced_code_keeps_text_and_language() {
        let t = theme();
        let lines = render(
            "text\n\n```rust\nfn main() {\n    let x = 1;\n}\n```\n\nafter",
            30,
            &t,
        );
        let code: Vec<&Line> = lines
            .iter()
            .filter(|l| matches!(l.meta, LineMeta::Code { .. }))
            .collect();
        assert_eq!(code.len(), 3);
        assert_eq!(code[1].text().trim_end(), "     let x = 1;");
        assert_eq!(
            code[0].meta,
            LineMeta::Code {
                lang: Some("rust".into())
            }
        );
        assert_eq!(lines[0].text(), "text");
        assert_eq!(lines[1].text(), "");
        assert_eq!(lines.last().map(Line::text), Some("after".to_string()));
        for row in &code {
            assert_eq!(
                row.width(),
                30,
                "rows are padded to the block width: {:?}",
                row.text()
            );
            assert_eq!(row.spans[0].style.bg, t.style(Role::CodeBlock).bg);
        }
    }

    #[test]
    fn code_without_a_language_and_indented_code() {
        let lines = render("```\nplain\n```", 20, &theme());
        assert_eq!(lines[0].meta, LineMeta::Code { lang: None });
        assert_eq!(lines[0].text().trim_end(), " plain");
        let indented = render("    four spaces", 20, &theme());
        assert_eq!(indented[0].meta, LineMeta::Code { lang: None });
        assert_eq!(indented[0].text().trim_end(), " four spaces");
    }

    #[test]
    fn info_string_keeps_only_the_first_word() {
        let lines = render("```python title=x\npass\n```", 20, &theme());
        assert_eq!(
            lines[0].meta,
            LineMeta::Code {
                lang: Some("python".into())
            }
        );
    }

    #[test]
    fn long_code_rows_are_broken_by_character_and_blank_rows_survive() {
        let lines = render("```\nabcdefghijklmnopqrstuvwxyz\n\nend\n```", 12, &theme());
        let rows: Vec<String> = text(&lines)
            .iter()
            .map(|s| s.trim_end().to_string())
            .collect();
        assert_eq!(
            rows,
            vec![" abcdefghijk", " lmnopqrstuv", " wxyz", "", " end"]
        );
        assert!(
            lines
                .iter()
                .all(|l| matches!(l.meta, LineMeta::Code { .. }))
        );
    }

    #[test]
    fn code_in_a_list_is_indented_with_the_item() {
        let lines = render("- item\n\n  ```sh\n  ls\n  ```", 20, &theme());
        let rows: Vec<String> = text(&lines)
            .iter()
            .map(|s| s.trim_end().to_string())
            .collect();
        assert_eq!(rows, vec!["\u{2022} item", "", "   ls"]);
    }

    #[test]
    fn rules_span_the_width() {
        let lines = render("above\n\n---\n\nbelow", 8, &theme());
        assert_eq!(
            text(&lines),
            vec!["above", "", "\u{2500}".repeat(8).as_str(), "", "below"]
        );
        assert_eq!(lines[2].meta, LineMeta::Rule);
    }

    #[test]
    fn tables_get_content_widths_a_header_and_a_rule() {
        let source = "| Name | Qty |\n|:-----|----:|\n| apple | 3 |\n| fig | 12 |";
        assert_eq!(
            md(source, 40),
            vec![
                "Name  \u{2502} Qty",
                "\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{253c}\u{2500}\u{2500}\u{2500}\u{2500}",
                "apple \u{2502}   3",
                "fig   \u{2502}  12",
            ]
        );
        let lines = render(source, 40, &theme());
        assert!(lines.iter().all(|l| l.meta == LineMeta::Table));
        let header = style_of(&lines[0], "Name").unwrap_or_default();
        assert!(header.attrs.contains(Attrs::BOLD));
    }

    #[test]
    fn table_cells_align_center_and_wide_text_counts_columns() {
        let source = "| a | b |\n|:-:|---|\n| \u{4f60}\u{597d} | x |";
        assert_eq!(
            md(source, 40),
            vec![
                " a   \u{2502} b",
                "\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{253c}\u{2500}\u{2500}",
                "\u{4f60}\u{597d} \u{2502} x"
            ]
        );
    }

    #[test]
    fn wide_tables_shrink_and_wrap_cells() {
        let source = "| key | description |\n|---|---|\n| a | one two three four five six |";
        let rows = md(source, 20);
        for row in &rows {
            assert!(crate::width::str_width(row) <= 20, "{row:?}");
        }
        assert!(rows.len() > 3, "the long cell wraps: {rows:?}");
        assert!(rows[0].starts_with("key"));
        assert!(rows.iter().any(|r| r.contains("three")));
    }

    #[test]
    fn table_with_only_a_header_row_renders_header_and_rule() {
        let rows = md("| a | b |\n|---|---|", 20);
        assert_eq!(
            rows,
            vec!["a \u{2502} b", "\u{2500}\u{2500}\u{253c}\u{2500}\u{2500}"]
        );
    }

    #[test]
    fn table_rows_with_missing_cells_are_padded() {
        let rows = md("| a | b | c |\n|---|---|---|\n| 1 |", 20);
        assert_eq!(rows.len(), 3);
        assert!(rows[2].starts_with("1 "));
    }

    #[test]
    fn html_is_shown_as_text() {
        assert_eq!(md("<div>hi</div>", 40), vec!["<div>hi</div>"]);
        assert_eq!(md("a <b>x</b> c", 40), vec!["a <b>x</b> c"]);
    }

    #[test]
    fn widths_below_the_markup_never_panic_and_never_loop() {
        let source = "# H\n\n> - [x] item *em* [l](http://u)\n\n```rs\ncode line\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---";
        for width in 0..8 {
            let lines = render(source, width, &theme());
            assert!(!lines.is_empty());
        }
    }

    #[test]
    fn every_row_fits_the_width() {
        let source = "# Heading with several words in it\n\nA paragraph with `inline code`, **strong text** and a [link](https://example.org/path) to follow.\n\n1. first item that is quite long indeed\n2. second\n   - nested bullet that also wraps around\n\n> quote that wraps around the edge of the screen\n\n```\nlong code line that has to be broken by character at some point\n```\n\n| column one | column two | column three |\n|---|---|---|\n| aaaaaaaaaaaaaa | bbbbbbbbbbbbbbbb | cccccccccccccc |";
        for width in [12usize, 17, 24, 31, 40, 80] {
            for row in render(source, width, &theme()) {
                assert!(
                    row.width() <= width,
                    "width {width}: {:?} is {}",
                    row.text(),
                    row.width()
                );
            }
        }
    }

    // ---- streaming ----

    #[test]
    fn open_code_fence_renders_as_code_to_the_end() {
        let lines = render("intro\n\n```python\nprint(1)\nprint(", 30, &theme());
        let code: Vec<String> = lines
            .iter()
            .filter(|l| matches!(l.meta, LineMeta::Code { .. }))
            .map(|l| l.text().trim_end().to_string())
            .collect();
        assert_eq!(code, vec![" print(1)", " print("]);
        let only_fence = render("```rust\n", 30, &theme());
        assert_eq!(only_fence.len(), 1);
        assert_eq!(
            only_fence[0].meta,
            LineMeta::Code {
                lang: Some("rust".into())
            }
        );
    }

    #[test]
    fn every_prefix_of_a_document_renders() {
        let source = "# T\n\nSome **bold** and *it* text with `code` and [a link](http://x.y).\n\n- one\n- two\n\n> q\n\n```rs\nlet a = 1;\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---\n";
        let mut cut = 0;
        while cut <= source.len() {
            if source.is_char_boundary(cut) {
                let prefix = &source[..cut];
                let lines = render(prefix, 24, &theme());
                let streamed = render_streaming(prefix, 24, &theme());
                for row in lines.iter().chain(streamed.iter()) {
                    assert!(row.width() <= 24, "{prefix:?}");
                }
            }
            cut += 1;
        }
    }

    #[test]
    fn half_a_table_is_text_until_the_delimiter_arrives() {
        assert_eq!(md("| a | b |", 20), vec!["| a | b |"]);
        assert_eq!(md("| a | b |\n|--", 20), vec!["| a | b | |--"]);
        assert_eq!(md("| a | b |\n|---|---|", 20).len(), 2);
        let rows = md("| a | b |\n|---|---|\n| 1 | 2", 20);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2], "1 \u{2502} 2");
    }

    #[test]
    fn render_shows_unclosed_markers_literally() {
        assert_eq!(md("hello **wor", 40), vec!["hello **wor"]);
    }

    #[test]
    fn streaming_closes_unclosed_emphasis_and_code() {
        let t = theme();
        let lines = render_streaming("hello **wor", 40, &t);
        assert_eq!(text(&lines), vec!["hello wor"]);
        assert!(style_of(&lines[0], "wor").is_some_and(|s| s.attrs.contains(Attrs::BOLD)));
        assert_eq!(text(&render_streaming("an *emph", 40, &t)), vec!["an emph"]);
        assert_eq!(text(&render_streaming("use `fo", 40, &t)), vec!["use fo"]);
        assert_eq!(
            text(&render_streaming("a ~~struck", 40, &t)),
            vec!["a struck"]
        );
        assert_eq!(
            text(&render_streaming("**bold and _it", 40, &t)),
            vec!["bold and it"]
        );
        let code = render_streaming("use `fo", 40, &t);
        assert_eq!(
            style_of(&code[0], "fo").map(|s| s.bg),
            Some(t.style(Role::InlineCode).bg)
        );
    }

    #[test]
    fn closing_leaves_finished_and_unrelated_text_alone() {
        for same in [
            "plain text",
            "**done** and `done`",
            "2 * 3 * 4",
            "snake_case_name is fine",
            "a * b",
            "trailing star *",
            "**",
            "",
            "```\nunclosed `tick in a fence",
            "```\n**in code\n```\nafter",
            "path\\*literal",
            "x `a` y `b` z",
        ] {
            assert_eq!(close_open_constructs(same), Cow::Borrowed(same), "{same:?}");
        }
    }

    #[test]
    fn closing_appends_in_reverse_order_and_trims_trailing_blanks() {
        assert_eq!(close_open_constructs("**a *b"), "**a *b***");
        assert_eq!(close_open_constructs("a **b  \n"), "a **b**");
        assert_eq!(close_open_constructs("see `x"), "see `x`");
        assert_eq!(close_open_constructs("see ``x`y"), "see ``x`y``");
    }

    #[test]
    fn closing_only_looks_at_the_last_paragraph_and_list_item() {
        assert_eq!(
            close_open_constructs("a **b\n\nsecond"),
            Cow::Borrowed("a **b\n\nsecond")
        );
        assert_eq!(
            close_open_constructs("- a **b\n- c"),
            Cow::Borrowed("- a **b\n- c")
        );
        assert_eq!(
            close_open_constructs("para line *one\nline two"),
            "para line *one\nline two*"
        );
        assert_eq!(
            close_open_constructs("```\ncode\n```\n**x"),
            "```\ncode\n```\n**x**"
        );
    }

    #[test]
    fn closing_handles_intraword_underscores() {
        assert_eq!(close_open_constructs("a _b"), "a _b_");
        assert_eq!(
            close_open_constructs("a snake_ca"),
            Cow::Borrowed("a snake_ca")
        );
    }
}
