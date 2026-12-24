//! Blocks and highlight spans of a Markdown text, as the `markdown` element of the original's terminal
//! library (`@mbears/opentui-core`) makes them.
//!
//! The library shows a text's own source without its marks: it cuts the text into blocks with the
//! lexer of `marked` ([`blocks`]), and a tree-sitter worker answers with the parts of a block that have
//! a style or are hidden ([`highlights`]). Here both come from the events of `pulldown-cmark` and
//! their places in the source. What a view does with them is not decided here.
//!
//! Where the parser and the original part ways the source decides, not the parser's text: a backslash
//! before a mark, an entity the original does not replace and the number signs that close a heading
//! stay. A label in brackets is a link without any definition.
//!
//! Left out of the worker's answer, because nothing of it can be seen: the groups `spell` and
//! `nospell`, spans without a character, and `punctuation.special` over blanks alone (the indent
//! of a list).

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{
    BrokenLink, CodeBlockKind, CowStr, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd,
};

use crate::code_spans::{CodeSpan, code_spans};

/// What a block of a text is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    /// Paragraphs, headings, lists, HTML and link definitions that follow each other.
    Joined,
    /// A block quote.
    Quote,
    /// A code block with what stands behind its opening fence (empty for an indented one).
    Code {
        /// The info string.
        info: String,
    },
    /// A rule over the whole width.
    Rule,
    /// A table.
    Table,
}

/// A block of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// What it is.
    pub kind: BlockKind,
    /// The byte of the text ([`unix_breaks`]) at which it starts.
    pub start: usize,
    /// The byte after its last one; line breaks after a block of its own are not counted.
    pub end: usize,
    /// What the element that shows it is given: the source of joined text and of a table, a quote
    /// without its marks, the code alone, nothing for a rule.
    pub text: String,
}

/// A part of a text that has a style or is hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Highlight {
    /// Its first byte.
    pub start: usize,
    /// The byte after its last one.
    pub end: usize,
    /// The group whose style it takes (`markup.strong`).
    pub group: &'static str,
    /// What stands in its place where marks are hidden.
    pub hidden: Option<&'static str>,
    /// Whether the line break after it is hidden too.
    pub hidden_line: bool,
    /// Whether it was found inside a line of text or in the code of another language, and not by the
    /// structure of the blocks. A blank after a hidden mark of the structure (`# `) is hidden too.
    pub inline: bool,
}

impl From<CodeSpan> for Highlight {
    fn from(span: CodeSpan) -> Self {
        Highlight {
            start: span.start,
            end: span.end,
            group: span.group,
            hidden: None,
            hidden_line: false,
            inline: true,
        }
    }
}

/// `text` with line breaks of one character, as the original's lexer reads it.
pub fn unix_breaks(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// The start of the line that holds byte `at`.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |found| found + 1)
}

/// The blocks of `source`.
pub fn blocks(source: &str) -> Vec<Block> {
    let source = unix_breaks(source);
    let source = source.as_ref();
    let mut found = Vec::new();
    // The end of the last block of its own, and the last block since then that takes the line breaks
    // after it into its source (a heading, HTML), or does not (a paragraph, a list).
    let (mut done, mut last): (usize, Option<(Range<usize>, bool)>) = (0, None);
    let mut depth = 0_usize;
    // Where to begin again behind a table that has more rows than the parser saw.
    let mut behind = None;
    let mut code = String::new();
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        let own = match &event {
            Event::Start(tag) => {
                depth += 1;
                if depth > 1 {
                    continue;
                }
                code.clear();
                match tag {
                    Tag::CodeBlock(CodeBlockKind::Indented) => BlockKind::Code {
                        info: String::new(),
                    },
                    Tag::CodeBlock(CodeBlockKind::Fenced(info)) => BlockKind::Code {
                        info: info.to_string(),
                    },
                    Tag::BlockQuote(_) => BlockKind::Quote,
                    Tag::Table(_) => BlockKind::Table,
                    other => {
                        let takes = matches!(other, Tag::Heading { .. } | Tag::HtmlBlock);
                        last = Some((range, takes));
                        continue;
                    }
                }
            }
            Event::End(_) => {
                depth -= 1;
                continue;
            }
            Event::Text(text) => {
                // The text of a code block, which stands in the list already.
                if depth == 1
                    && let Some(Block {
                        kind: BlockKind::Code { .. },
                        text: code,
                        end,
                        ..
                    }) = found.last_mut()
                    && range.start < *end
                {
                    code.push_str(text);
                }
                continue;
            }
            Event::Rule if depth == 0 => BlockKind::Rule,
            _ => continue,
        };
        let start = line_start(source, range.start);
        push_joined(source, done..start, last.take(), &mut found);
        done = range.end;
        let mut end = range.start + source[range.clone()].trim_end_matches('\n').len();
        if own == BlockKind::Table {
            let whole = table_end(source, end);
            behind = (whole > end).then_some(whole);
            end = whole;
        }
        let text = match own {
            BlockKind::Quote => quote_text(&source[start..end]),
            BlockKind::Table => source[start..end].to_string(),
            _ => String::new(),
        };
        found.push(Block {
            kind: own,
            start,
            end,
            text,
        });
        if behind.is_some() {
            break;
        }
    }
    if behind.is_none() {
        push_joined(source, done..source.len(), last, &mut found);
    }
    for block in &mut found {
        if matches!(block.kind, BlockKind::Code { .. }) {
            let indented = !is_fence(&source[block.start..block.end]);
            let kept = if indented {
                block.text.trim_end_matches('\n')
            } else {
                block.text.strip_suffix('\n').unwrap_or(&block.text)
            };
            block.text = kept.to_string();
        }
    }
    if let Some(from) = behind {
        found.extend(blocks(&source[from..]).into_iter().map(|block| Block {
            start: block.start + from,
            end: block.end + from,
            ..block
        }));
    }
    found
}

/// The end of the table whose last row for the parser ends at byte `end`. For the original every line
/// is a row until one is blank or starts another block; the parser ends a table before a line that
/// starts with any number and a dot, and before a `|` alone.
fn table_end(source: &str, mut end: usize) -> usize {
    while let Some(rest) = source[end..].strip_prefix('\n') {
        let line = rest.split('\n').next().unwrap_or_default();
        if ends_table(line) {
            break;
        }
        end += 1 + line.len();
    }
    end
}

/// Whether a line behind a table is no row of it (the original's `gfmTable`): it is blank, or starts a
/// heading, a quote, code, a rule, HTML, or a list with a sign or the number 1.
fn ends_table(line: &str) -> bool {
    let body = line.trim_start_matches(' ');
    if line.len() - body.len() > 3 || body.trim().is_empty() {
        return true;
    }
    let level = body.len() - body.trim_start_matches('#').len();
    let heading =
        (1..=6).contains(&level) && body[level..].chars().next().is_none_or(char::is_whitespace);
    let list = ["* ", "+ ", "- ", "1. ", "1) "];
    let rule = ['-', '_', '*'].iter().any(|mark| {
        let marks = body.chars().filter(|c| c != &' ');
        marks.clone().count() > 2 && marks.clone().all(|c| c == *mark)
    });
    heading
        || rule
        || is_fence(body)
        || body.starts_with(['>', '\t', '<'])
        || list.iter().any(|start| body.starts_with(start))
}

fn is_fence(code: &str) -> bool {
    let code = code.trim_start_matches(' ');
    code.starts_with("```") || code.starts_with("~~~")
}

/// The block of everything in `room` that is no block of its own, if there is something. `last` is the
/// last block the parser found there; one behind it is a link definition, for which it has no event.
fn push_joined(
    source: &str,
    room: Range<usize>,
    last: Option<(Range<usize>, bool)>,
    found: &mut Vec<Block>,
) {
    let blank = |line: &str| line.trim_matches([' ', '\t', '\n']).is_empty();
    let mut at = room.start;
    let (mut start, mut end) = (None, room.start);
    for line in source[room.clone()].split_inclusive('\n') {
        if !blank(line) {
            start.get_or_insert(at);
            end = at + line.trim_end_matches('\n').len();
        }
        at += line.len();
    }
    let Some(start) = start else { return };
    // The original keeps one line break: where only one follows, and after what takes them all.
    let after = &source[end..room.end];
    let takes = last.is_none_or(|(range, takes)| takes || range.end < end);
    if after == "\n" || takes && after.starts_with('\n') {
        end += 1;
    }
    found.push(Block {
        kind: BlockKind::Joined,
        start,
        end,
        text: source[start..end].to_string(),
    });
}

/// A quote without its outer marks. A line of `=` or `-` that belongs to it without a mark is moved
/// in, so that it does not make a heading.
fn quote_text(quote: &str) -> String {
    let lines = quote.split('\n').enumerate().map(|(at, line)| {
        let bare = line.trim_start_matches(' ');
        let near = line.len() - bare.len() <= 3;
        if near && let Some(rest) = bare.strip_prefix('>') {
            return Cow::Borrowed(rest.strip_prefix([' ', '\t']).unwrap_or(rest));
        }
        let rule = bare.trim_end_matches(' ');
        let drawn = |mark: char| !rule.is_empty() && rule.chars().all(|one| one == mark);
        if at > 0 && near && (drawn('=') || drawn('-')) {
            return Cow::Owned(format!("    {bare}"));
        }
        Cow::Borrowed(line)
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The language whose parser colours a code block with this info string, if the original has one.
pub fn code_language(info: &str) -> Option<&'static str> {
    let word = info.split_whitespace().next()?.to_lowercase();
    Some(match word.as_str() {
        "javascript" | "js" | "jsx" | "javascriptreact" => "javascript",
        "typescript" | "ts" | "tsx" | "typescriptreact" => "typescript",
        "markdown" | "md" => "markdown",
        "zig" => "zig",
        _ => return None,
    })
}

/// The entities the original replaces.
const ENTITIES: [(&str, &str); 7] = [
    ("&nbsp;", ""),
    ("&lt;", "<"),
    ("&gt;", ">"),
    ("&amp;", "&"),
    ("&quot;", "\""),
    ("&ensp;", " "),
    ("&emsp;", " "),
];

/// The highlights of `text`, by their starts; of two with one start the outer one comes first.
/// `text` has line breaks of one character.
pub fn highlights(text: &str) -> Vec<Highlight> {
    spans_of(text, false)
}

/// The language whose parser colours a code block inside joined text or a quote, and how long the word
/// for it is. Unlike the info string of a block of its own the word is taken as it is written, and a
/// brace or a comma ends it.
fn inner_language(info: &str) -> (usize, Option<&'static str>) {
    let ends = |one: char| one.is_whitespace() || matches!(one, '{' | '}' | ',');
    let word = &info[..info.find(ends).unwrap_or(info.len())];
    let lower = !word.contains(char::is_uppercase);
    (word.len(), code_language(word).filter(|_| lower))
}

/// The highlights of code in another language that starts at byte `at` of the text around it.
/// Markdown inside Markdown has those of its structure alone: the worker asks no third parser.
fn inner_highlights(code: &str, language: &str, at: usize) -> Vec<Highlight> {
    let mut found: Vec<Highlight> = match code_spans(code, language) {
        Some(spans) => {
            let seen = spans.into_iter().filter(|one| one.group != "spell");
            seen.map(Highlight::from).collect()
        }
        None => spans_of(code, true),
    };
    for one in &mut found {
        (one.start, one.end, one.inline) = (one.start + at, one.end + at, true);
    }
    found
}

/// [`highlights`]; of a text that is `nested` in another one those of the structure alone.
fn spans_of(text: &str, nested: bool) -> Vec<Highlight> {
    // Any label in brackets is a link.
    let known = |_: BrokenLink<'_>| Some((CowStr::from(""), CowStr::from("")));
    let parser = Parser::new_with_broken_link_callback(text, options(), Some(known));
    let mut spans = Spans {
        text,
        blocks: Vec::new(),
        inline: Vec::new(),
        links: Vec::new(),
        quotes: Vec::new(),
        written: 0,
        code: false,
        head: false,
        drawn: false,
        headed: None,
        inside: 0,
        nested,
        inner: None,
    };
    let mut events = parser.into_offset_iter();
    for (event, range) in events.by_ref() {
        spans.event(event, range);
    }
    for (_, definition) in events.reference_definitions().iter() {
        spans.definition(definition.span.clone());
    }
    let mut found = spans.blocks;
    if !nested {
        found.append(&mut spans.inline);
    }
    found.sort_by_key(|one| one.start);
    found
}

/// The code of an open block that another parser colours.
struct Inner {
    language: &'static str,
    /// The place of the block's own style in the blocks: it falls when there is code.
    style: usize,
    /// The first byte of the code, once it was seen, and the byte after its last one.
    start: Option<usize>,
    end: usize,
}

/// What [`highlights`] has found so far.
struct Spans<'a> {
    text: &'a str,
    /// Those of the structure, and those inside a line.
    blocks: Vec<Highlight>,
    inline: Vec<Highlight>,
    /// The links that are open: how many inline highlights stood before each, and the end of the last
    /// thing seen in its label.
    links: Vec<(usize, usize)>,
    /// The quotes that are open: whether text was seen in each.
    quotes: Vec<bool>,
    /// The end of the last text, to tell a backslash before a mark.
    written: usize,
    /// Whether a code block or the head of a table is open, and whether the last table is one for the
    /// worker.
    code: bool,
    head: bool,
    drawn: bool,
    /// The end of the last heading.
    headed: Option<usize>,
    /// The end of the lists and quotes seen so far.
    inside: usize,
    /// Whether the text is Markdown inside Markdown.
    nested: bool,
    inner: Option<Inner>,
}

impl Spans<'_> {
    fn block(&mut self, range: Range<usize>, group: &'static str) {
        self.blocks.push(Highlight {
            start: range.start,
            end: range.end,
            group,
            hidden: None,
            hidden_line: false,
            inline: false,
        });
    }

    fn hide(&mut self, range: Range<usize>, group: &'static str, line: bool) {
        self.block(range, group);
        if let Some(one) = self.blocks.last_mut() {
            (one.hidden, one.hidden_line) = (Some(""), line);
        }
    }

    fn mark(&mut self, range: Range<usize>, group: &'static str, hidden: Option<&'static str>) {
        self.inline.push(Highlight {
            start: range.start,
            end: range.end,
            group,
            hidden,
            hidden_line: false,
            inline: true,
        });
    }

    /// `range` in `group`, with `width` hidden characters at each end.
    fn marked(&mut self, range: &Range<usize>, group: &'static str, width: usize) {
        self.mark(range.clone(), group, None);
        self.mark(range.start..range.start + width, "conceal", Some(""));
        self.mark(range.end - width..range.end, "conceal", Some(""));
    }

    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        let text = self.text;
        if let Some((_, seen)) = self.links.last_mut()
            && !matches!(event, Event::End(TagEnd::Link | TagEnd::Image))
        {
            *seen = (*seen).max(range.end);
        }
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(TagEnd::Link) => self.close_link(range, false),
            Event::End(TagEnd::Image) => self.close_link(range, true),
            Event::End(TagEnd::CodeBlock) => self.code_end(),
            Event::Text(_) if self.code => self.code_text(range.start),
            Event::End(TagEnd::TableHead) => self.head = false,
            Event::End(TagEnd::BlockQuote(_)) => {
                // The original gives a code block no style of its own beside text in the same quote.
                if self.quotes.pop() == Some(true) {
                    self.blocks.retain(|one| {
                        one.group != "markup.raw.block"
                            || one.hidden.is_some()
                            || !range.contains(&one.start)
                    });
                    self.saw_text();
                }
            }
            Event::Text(_) if !self.code => {
                self.saw_text();
                let from = range.start;
                if from > self.written && text[..from].ends_with('\\') {
                    let mark = text[from..].chars().next().map_or(0, char::len_utf8);
                    self.mark(from - 1..from + mark, "string.escape", None);
                }
                let entity = ENTITIES.iter().find(|one| one.0 == &text[range.clone()]);
                if let Some((_, shown)) = entity {
                    self.mark(range.clone(), "character.special", Some(shown));
                }
                self.written = range.end;
            }
            Event::Code(_) => {
                self.saw_text();
                let code = &text[range.clone()];
                let width = code.len() - code.trim_start_matches('`').len();
                self.marked(&range, "markup.raw", width);
                self.written = range.end;
            }
            Event::HardBreak => {
                self.mark(range.clone(), "string.escape", None);
                self.written = range.end;
            }
            Event::TaskListMarker(done) => {
                let start = range.start;
                let rest = &text[start + 3..];
                if rest.trim_start_matches([' ', '\t']).starts_with('\n') {
                    // A box with nothing behind it on its line is a link for the worker.
                    self.mark(start..start + 1, "markup.link", Some(""));
                    self.mark(start + 1..start + 2, "markup.link.label", None);
                    self.mark(start + 2..start + 3, "markup.link", Some(""));
                    self.written = range.end;
                    return;
                }
                let group = if done {
                    "markup.list.checked"
                } else {
                    "markup.list.unchecked"
                };
                self.block(range.start..range.start + 3, group);
                self.written = range.end;
            }
            Event::Rule => self.block(range, "punctuation.special"),
            _ => {}
        }
    }

    fn saw_text(&mut self) {
        if let Some(seen) = self.quotes.last_mut() {
            *seen = true;
        }
    }

    fn start(&mut self, tag: Tag<'_>, range: Range<usize>) {
        let text = self.text;
        match tag {
            Tag::Heading { level, .. } => self.heading(level, range),
            Tag::Item => {
                self.inside = self.inside.max(range.end);
                let item = &text[range.clone()];
                let bare = item.trim_start_matches([' ', '\t']);
                let start = range.start + item.len() - bare.len();
                let digits =
                    bare.len() - bare.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let mark = digits + 1;
                let blank = bare[mark.min(bare.len())..].starts_with([' ', '\t']);
                // A mark that ends the text is no list for the worker yet.
                if start + mark < text.len() {
                    self.block(start..start + mark + usize::from(blank), "markup.list");
                }
            }
            Tag::BlockQuote(_) => {
                self.quotes.push(false);
                self.inside = self.inside.max(range.end);
                self.block(range.clone(), "markup.quote");
                let mut at = line_start(text, range.start);
                for line in text[at..range.end].split_inclusive('\n') {
                    let from = at.max(range.start);
                    let rest = &text[from..at + line.len()];
                    let mark = rest.find(|c| c != ' ' && c != '\t');
                    if let Some(mark) = mark.filter(|mark| rest[*mark..].starts_with('>')) {
                        let blank = rest[mark + 1..].starts_with([' ', '\t']);
                        let mark = from + mark;
                        self.block(mark..mark + 1 + usize::from(blank), "punctuation.special");
                    }
                    at += line.len();
                }
            }
            Tag::CodeBlock(kind) => {
                self.code = true;
                self.code_block(&kind, range);
            }
            // The worker sees no table before the line under its head has ended.
            Tag::Table(_) => {
                self.drawn = text[range.clone()].matches('\n').count() > 1;
                if self.drawn {
                    self.table(range);
                }
            }
            Tag::TableHead => self.head = self.drawn,
            Tag::TableCell if self.head => {
                let cell = &text[range.clone()];
                let start = range.start + cell.len() - cell.trim_start().len();
                self.block(start..range.end, "markup.heading");
                if let Some(one) = self.blocks.last_mut() {
                    one.inline = true;
                }
            }
            Tag::Emphasis => self.marked(&range, "markup.italic", 1),
            Tag::Strong => {
                self.marked(&range, "markup.strong", 1);
                let inner = range.start + 1..range.end - 1;
                self.mark(inner.start..inner.start + 1, "conceal", Some(""));
                self.mark(inner.end - 1..inner.end, "conceal", Some(""));
            }
            Tag::Strikethrough => {
                self.marked(&range, "markup.strikethrough", 1);
                // Two marks on each side are one struck text in another.
                if text[range.clone()].starts_with("~~") {
                    let inner = range.start + 1..range.end - 1;
                    self.marked(&inner, "markup.strikethrough", 1);
                }
            }
            Tag::Link {
                link_type: LinkType::Autolink,
                ..
            } => {
                self.links.push((self.inline.len(), range.start));
                self.mark(range, "markup.link.url", None);
            }
            Tag::Link { .. } | Tag::Image { .. } => {
                self.links.push((self.inline.len(), range.start));
            }
            _ => {}
        }
    }

    /// Whether the worker sees no heading in `heading`, a mark in a last line without its line break
    /// (nor does it in a text over a line of `=` or `-`). Its grammar wants the line break: it either
    /// adds the missing one or drops the mark as an error, whichever costs less, and a short text is
    /// cheap to drop (the 506 rows of `markdown_short_probe.out`).
    fn lost(&self, heading: &str, start: usize, behind_heading: bool) -> bool {
        let words = heading.trim_start_matches('#');
        let before = &self.text[..start];
        if before.chars().all(|one| matches!(one, ' ' | '\t')) {
            let units = self.text.encode_utf16().count();
            let punctuation = words.contains(|one: char| one.is_ascii_punctuation());
            return !punctuation && units < if words.is_empty() { 6 } else { 5 };
        }
        // Behind other text only a mark without words is lost, unless it is the first thing of a list
        // item or stands right behind a heading.
        let line = before[line_start(before, start)..].trim_end();
        let in_item = !line.is_empty() && !line.ends_with('>');
        words.is_empty() && !in_item && !behind_heading
    }

    /// Where a block at `start` begins for the worker: outside lists and quotes the blanks before it
    /// on its line belong to it.
    fn indent(&self, start: usize) -> usize {
        let line = line_start(self.text, start);
        let blank = self.text[line..start].trim_matches([' ', '\t']).is_empty();
        if blank && start >= self.inside {
            line
        } else {
            start
        }
    }

    fn heading(&mut self, level: HeadingLevel, range: Range<usize>) {
        let (group, width) = match level {
            HeadingLevel::H1 => ("markup.heading.1", 1),
            HeadingLevel::H2 => ("markup.heading.2", 2),
            HeadingLevel::H3 => ("markup.heading.3", 3),
            HeadingLevel::H4 => ("markup.heading.4", 4),
            HeadingLevel::H5 => ("markup.heading.5", 5),
            HeadingLevel::H6 => ("markup.heading.6", 6),
        };
        let heading = self.text[range.clone()].trim_end();
        let grows = !self.text[range.start + heading.len()..].contains('\n');
        let behind_heading = self.headed == Some(range.start);
        self.headed = Some(range.end);
        if grows && (!heading.starts_with('#') || self.lost(heading, range.start, behind_heading)) {
            return;
        }
        if heading.starts_with('#') {
            let start = self.indent(range.start);
            self.block(start..range.end, group);
            self.hide(start..range.start + width, "conceal", false);
        } else {
            // A line of `=` or `-` under the text.
            let under = range.start + heading.rfind('\n').map_or(0, |at| at + 1);
            self.block(range.start..under, group);
            self.block(under..range.start + heading.len(), group);
        }
    }

    fn code_block(&mut self, kind: &CodeBlockKind<'_>, range: Range<usize>) {
        let CodeBlockKind::Fenced(info) = kind else {
            self.block(self.indent(range.start)..range.end, "markup.raw.block");
            return;
        };
        let code = &self.text[range.clone()];
        let bare = code.trim_start_matches([' ', '\t']);
        let start = range.start + code.len() - bare.len();
        let width = |line: &str| {
            let mark = line.chars().next().filter(|mark| matches!(mark, '`' | '~'));
            mark.map_or(0, |mark| line.len() - line.trim_start_matches(mark).len())
        };
        let open = width(bare);
        let style = self.blocks.len();
        self.block(start..range.end, "markup.raw.block");
        self.hide(start..start + open, "markup.raw.block", true);
        // The whole info string is the label; only the word for the language is hidden.
        let line = &bare[open..bare.find('\n').unwrap_or(bare.len())];
        let label = line.trim();
        let (word, language) = inner_language(label);
        if !info.is_empty() && !label.is_empty() {
            let at = start + open + line.len() - line.trim_start().len();
            self.block(at..at + label.len(), "label");
            self.hide(at..at + word, "label", true);
        }
        let mut end = range.end;
        let body = code.trim_end();
        if let Some(line) = body.rfind('\n') {
            let last = &body[line + 1..];
            let fence = last.trim_start_matches([' ', '\t', '>']);
            let closes = width(fence) >= open && width(fence) == fence.len();
            let behind = range.start + body.len();
            // The worker sees no closing fence of tildes before its line has ended.
            let ended = !fence.starts_with('~') || self.text[behind..].contains('\n');
            if closes && fence.chars().next() == bare.chars().next() {
                end = behind - fence.len();
                if ended {
                    self.hide(self.indent(end)..behind, "markup.raw.block", true);
                }
            }
        }
        self.inner = language.filter(|_| !self.nested).map(|language| Inner {
            language,
            style,
            start: None,
            end,
        });
    }

    /// Text inside a code block: the first one says where the code starts.
    fn code_text(&mut self, at: usize) {
        if let Some(inner) = &mut self.inner {
            inner.start.get_or_insert(at);
        }
    }

    /// The end of a code block: code that another parser colours takes the place of its style.
    fn code_end(&mut self) {
        self.code = false;
        if let Some(inner) = self.inner.take()
            && let Some(start) = inner.start
        {
            self.blocks.remove(inner.style);
            let range = start..inner.end.max(start);
            // The marks of a quote around the code lie inside it.
            for one in &mut self.blocks {
                one.inline |= range.contains(&one.start) && one.end <= range.end;
            }
            let code = &self.text[range];
            let found = inner_highlights(code, inner.language, start);
            self.inline.extend(found);
        }
    }

    fn table(&mut self, range: Range<usize>) {
        let table = &self.text[range.clone()];
        let mut at = range.start;
        for (row, line) in table.split_inclusive('\n').enumerate() {
            let mut escaped = false;
            let mut dashes: Option<usize> = None;
            for (place, one) in line.char_indices() {
                let place = at + place;
                let dash = row == 1 && matches!(one, '-' | ':');
                if dash {
                    dashes.get_or_insert(place);
                } else if let Some(from) = dashes.take() {
                    self.block(from..place, "punctuation.special");
                }
                if one == '|' && !escaped {
                    self.block(place..place + 1, "punctuation.special");
                }
                escaped = one == '\\' && !escaped;
            }
            at += line.len();
            if let Some(from) = dashes {
                self.block(from..at, "punctuation.special");
            }
        }
    }

    /// The parts of the link or image that ends, put before what was found in its label.
    fn close_link(&mut self, mut range: Range<usize>, image: bool) {
        let Some((before, seen)) = self.links.pop() else {
            return;
        };
        let text = self.text;
        // The parser does not count the empty brackets of `[label][]` as its own.
        if text[..range.end].ends_with(']') && text[range.end..].starts_with("[]") {
            range.end += 2;
        }
        self.written = range.end;
        if text[range.start..].starts_with('<') {
            return;
        }
        let inside = self.inline.split_off(before);
        let open = range.start + usize::from(image);
        let label = open + 1;
        let from = seen.max(label);
        let close = text[from..range.end].find(']').map_or(from, |at| from + at);
        let rest = &text[close + 1..range.end];
        let hidden = Some("");
        let direct = rest.starts_with('(');
        if image {
            self.mark(range.start..open, "markup.link", hidden);
        }
        if direct && !image {
            self.mark(open..label, "markup.link", None);
            self.mark(open..label, "conceal", hidden);
        } else {
            self.mark(open..label, "markup.link", hidden);
        }
        self.mark(label..close, "markup.link.label", None);
        self.inline.extend(inside);
        if direct && !image {
            self.mark(close..close + 1, "markup.link.bracket.close", None);
            self.mark(close..close + 1, "conceal", Some(" "));
        } else {
            self.mark(close..close + 1, "markup.link", hidden);
        }
        if direct {
            let hidden = hidden.filter(|_| image);
            self.mark(close + 1..close + 2, "markup.link", hidden);
            let (target, title) = target_and_title(text, close + 2..range.end - 1);
            if image {
                self.mark(target.clone(), "markup.link", hidden);
            }
            self.mark(target, "markup.link.url", None);
            if let Some(title) = title {
                self.mark(title, "markup.link.label", None);
            }
            self.mark(range.end - 1..range.end, "markup.link", hidden);
        } else if rest == "[]" {
            self.mark(close + 1..close + 2, "markup.link", hidden);
            self.mark(close + 2..close + 3, "markup.link", hidden);
        } else if !rest.is_empty() {
            self.mark(close + 1..range.end, "markup.link", hidden);
            self.mark(close + 1..range.end, "markup.link.label", None);
        }
    }

    /// `[label]: address "title"`.
    fn definition(&mut self, range: Range<usize>) {
        let text = self.text;
        let Some(end) = text[range.clone()].find("]:") else {
            return;
        };
        let end = range.start + end + 1;
        self.block(range.start..end, "markup.link.label");
        self.block(end..end + 1, "punctuation.delimiter");
        let (target, title) = target_and_title(text, end + 1..range.end);
        self.block(target, "markup.link.url");
        if let Some(title) = title {
            self.block(title, "markup.link.label");
        }
    }
}

/// The places of an address and of the title behind it.
fn target_and_title(text: &str, range: Range<usize>) -> (Range<usize>, Option<Range<usize>>) {
    let blank = |c: char| c.is_ascii_whitespace();
    let trimmed = |range: Range<usize>| {
        let part = &text[range.clone()];
        let start = range.start + part.len() - part.trim_start_matches(blank).len();
        start..start + part.trim_matches(blank).len()
    };
    let all = trimmed(range);
    let part = &text[all.clone()];
    let width = if part.starts_with('<') {
        part.find('>').map(|at| at + 1)
    } else {
        part.find(blank)
    };
    let target = all.start..all.start + width.unwrap_or(part.len());
    let title = trimmed(target.end..all.end);
    (target, Some(title).filter(|title| !title.is_empty()))
}

/// The cells of a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The row over the line. A view gives its cells one style, whatever their groups say.
    pub head: Vec<Cell>,
    /// The rows under it, each with as many cells as the head; none for a table with a head alone,
    /// which the original shows as its source.
    pub rows: Vec<Vec<Cell>>,
}

/// What a cell shows: texts, each with the group whose style it takes (`default` for plain text). A
/// cell without a text holds one blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// The texts, from left to right; none is empty.
    pub pieces: Vec<(String, &'static str)>,
}

/// The cells of `block`, a table among the [`blocks`] of `source`. The whole text is needed, because
/// a label in brackets is a link here only when the text defines it.
///
/// The original draws cells from its lexer's own tokens and not from the worker's answer, so they do
/// not follow [`highlights`]: of marks inside each other the inner one alone counts, a link shows its
/// address behind its label, and a bare address is a link.
pub fn table(source: &str, block: &Block) -> Table {
    let source = unix_breaks(source);
    let (mut table, end) = parsed_table(&source, block.start);
    // The rows the parser did not see. Each is read alone under the head, with a `|` before it; the
    // whole text stands behind it for the definitions of links.
    let head: Vec<&str> = block.text.split('\n').take(2).collect();
    let more = source.get(end..block.end).unwrap_or_default();
    for line in more.split('\n').filter(|line| !line.is_empty()) {
        let row = match line.trim() {
            "|" => None,
            line => {
                let bar = if line.starts_with('|') { "" } else { "|" };
                let alone = format!("{}\n{bar}{line}\n\n{source}", head.join("\n"));
                parsed_table(&alone, 0).0.rows.into_iter().next()
            }
        };
        let blank = Cell {
            pieces: vec![(" ".to_string(), "default")],
        };
        table
            .rows
            .push(row.unwrap_or_else(|| vec![blank; table.head.len()]));
    }
    table
}

/// The first table of `source` from byte `start` on as the parser sees it, and its end without the
/// line breaks behind it.
fn parsed_table(source: &str, start: usize) -> (Table, usize) {
    let mut table = Table {
        head: Vec::new(),
        rows: Vec::new(),
    };
    let mut end = source.len();
    let mut cell: Option<CellPieces<'_>> = None;
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        if range.start < start {
            continue;
        }
        match event {
            Event::Start(Tag::TableRow) => table.rows.push(Vec::new()),
            Event::Start(Tag::TableCell) => cell = Some(CellPieces::new(source)),
            Event::End(TagEnd::TableCell) => {
                let done = cell.take().map(CellPieces::done);
                table
                    .rows
                    .last_mut()
                    .unwrap_or(&mut table.head)
                    .extend(done);
            }
            Event::End(TagEnd::Table) => {
                end = range.start + source[range].trim_end_matches('\n').len();
                break;
            }
            event => {
                if let Some(cell) = &mut cell {
                    cell.event(event, range);
                }
            }
        }
    }
    (table, end)
}

/// What a cell holds so far.
struct CellPieces<'a> {
    source: &'a str,
    pieces: Vec<(String, &'static str)>,
    /// The groups of the marks that are open, and the address of each that is a link.
    open: Vec<(&'static str, Option<String>)>,
    /// Text that may still go on, and the byte after it.
    text: String,
    end: usize,
    /// The images that are open, with where the outer one's description starts and ends.
    images: usize,
    description: Range<usize>,
}

impl<'a> CellPieces<'a> {
    fn new(source: &'a str) -> CellPieces<'a> {
        CellPieces {
            source,
            pieces: Vec::new(),
            open: Vec::new(),
            text: String::new(),
            end: 0,
            images: 0,
            description: 0..0,
        }
    }

    fn done(mut self) -> Cell {
        self.flush();
        if self.pieces.is_empty() {
            self.pieces.push((" ".to_string(), "default"));
        }
        Cell {
            pieces: self.pieces,
        }
    }

    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        if self.images > 0 {
            match event {
                Event::Start(Tag::Image { .. }) => self.images += 1,
                Event::End(TagEnd::Image) => self.images -= 1,
                _ => {}
            }
            if self.images > 0 {
                self.description.end = self.description.end.max(range.end);
            } else {
                let text = without_backslashes(&self.source[self.description.clone()]);
                let text = if text.is_empty() { "image" } else { &text };
                self.push(text, "markup.link.label");
            }
            return;
        }
        if let Event::Text(_) = event {
            let text = &self.source[range.clone()];
            let gap = self.source.get(self.end..range.start);
            // A line in a cell loses its backslash before the cell is read.
            if gap != Some("") && !(gap == Some("\\") && text.starts_with('|')) {
                self.flush();
            }
            self.text.push_str(&text.replace("\\|", "|"));
            self.end = range.end;
            return;
        }
        self.flush();
        match event {
            Event::Code(code) => self.push(&code, "markup.raw"),
            Event::InlineHtml(html) => self.push(&html, "default"),
            Event::Start(Tag::Emphasis) => self.open.push(("markup.italic", None)),
            Event::Start(Tag::Strong) => self.open.push(("markup.strong", None)),
            Event::Start(Tag::Strikethrough) => self.open.push(("markup.strikethrough", None)),
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                let scheme = match link_type {
                    LinkType::Email => "mailto:",
                    _ => "",
                };
                let address = format!("{scheme}{dest_url}");
                self.open.push(("markup.link.label", Some(address)));
            }
            Event::Start(Tag::Image { .. }) => {
                self.images = 1;
                self.description = range.start + 2..range.start + 2;
            }
            Event::End(_) => {
                if let Some((_, Some(address))) = self.open.pop() {
                    self.push_address(&address);
                }
            }
            _ => {}
        }
    }

    /// Adds `text`, joined with what stands before it when that has the same group.
    fn push(&mut self, text: &str, group: &'static str) {
        if text.is_empty() {
            return;
        }
        match self.pieces.last_mut() {
            Some((before, same)) if *same == group => before.push_str(text),
            _ => self.pieces.push((text.to_string(), group)),
        }
    }

    /// What stands behind the label of a link.
    fn push_address(&mut self, address: &str) {
        self.push(" (", "markup.link");
        self.push(address, "markup.link.url");
        self.push(")", "markup.link");
    }

    /// Adds the text that has come to its end; the bare addresses in it are links.
    fn flush(&mut self) {
        let text = std::mem::take(&mut self.text);
        let group = self.open.last().map_or("default", |mark| mark.0);
        let in_link = self.open.iter().any(|mark| mark.1.is_some());
        let mut from = 0;
        while !in_link && let Some((range, scheme)) = bare_address(&text, from) {
            self.push(&text[from..range.start], group);
            self.push(&text[range.clone()], "markup.link.label");
            self.push_address(&format!("{scheme}{}", &text[range.clone()]));
            from = range.end;
        }
        self.push(&text[from..], group);
    }
}

/// `text` without the backslash before a mark of ASCII.
fn without_backslashes(text: &str) -> String {
    let mut shown = String::new();
    let mut letters = text.chars().peekable();
    while let Some(one) = letters.next() {
        match letters.peek() {
            Some(next) if one == '\\' && next.is_ascii_punctuation() => {
                shown.extend(letters.next());
            }
            _ => shown.push(one),
        }
    }
    shown
}

/// The first bare address in `text` from byte `from` on, and what its link has before it.
fn bare_address(text: &str, from: usize) -> Option<(Range<usize>, &'static str)> {
    text[from..].char_indices().find_map(|(at, one)| {
        let at = from + at;
        if one == '@' {
            return mail_address(text, from, at).map(|range| (range, "mailto:"));
        }
        let rest = &text[at..];
        let starts = |scheme: &str| {
            let start = rest.get(..scheme.len());
            start.is_some_and(|start| start.eq_ignore_ascii_case(scheme))
        };
        let scheme = ["https://", "http://", "ftp://"]
            .into_iter()
            .find(|scheme| starts(scheme));
        let (before, host) = match scheme {
            Some(scheme) => ("", &rest[scheme.len()..]),
            None => ("http://", rest.strip_prefix("www.")?),
        };
        if !host.starts_with(|one: char| one.is_ascii_alphanumeric() || one == '-') {
            return None;
        }
        let end = rest.find(|one: char| one.is_whitespace() || one == '<');
        let mut address = &rest[..end.unwrap_or(rest.len())];
        loop {
            let shorter = without_last_marks(address);
            if shorter.len() == address.len() {
                break;
            }
            address = shorter;
        }
        (!address.is_empty()).then(|| (at..at + address.len(), before))
    })
}

/// `address` up to what does not belong to it: a mark at its end, a bracket that is not closed, an
/// entity at its end.
fn without_last_marks(address: &str) -> &str {
    let is_mark = |one: char| "?!.,:;*_'\"~)".contains(one);
    let mut at = 0;
    while let Some(one) = address[at..].chars().next() {
        let rest = &address[at..];
        if one == '(' {
            match rest.find(')') {
                Some(close) => at += close + 1,
                None => break,
            }
        } else if one == '&' {
            let name = rest[1..].strip_suffix(';').unwrap_or_default();
            if !name.is_empty() && name.chars().all(|one| one.is_ascii_alphanumeric()) {
                break;
            }
            at += 1;
        } else if is_mark(one) {
            let marks = rest.len() - rest.trim_start_matches(is_mark).len();
            if marks == rest.len() {
                at += marks - 1;
                break;
            }
            at += marks;
        } else {
            at += one.len_utf8();
        }
    }
    &address[..at]
}

/// The mail address around the `@` at byte `at` of `text`, which starts at `from` or behind it.
fn mail_address(text: &str, from: usize, at: usize) -> Option<Range<usize>> {
    let of_word = |one: char| one.is_ascii_alphanumeric() || ".!#$%&'*+/=?_`{|}~-".contains(one);
    let before = &text[from..at];
    let name = &before[before.trim_end_matches(of_word).len()..];
    let of_name = |one: char| one.is_ascii_alphanumeric() || "._+-".contains(one);
    if name.is_empty() || !name.chars().all(of_name) {
        return None;
    }
    let of_label = |one: char| one.is_ascii_alphanumeric() || "-_".contains(one);
    let host = &text[at + 1..];
    let mut end = host.len() - host.trim_start_matches(of_label).len();
    if end == 0 {
        return None;
    }
    let first = end;
    while let Some(rest) = host[end..].strip_prefix('.') {
        let label = &rest[..rest.len() - rest.trim_start_matches(of_label).len()];
        let whole = label.trim_end_matches(['-', '_']);
        if whole.is_empty() {
            break;
        }
        end += 1 + whole.len();
    }
    let goes_on = host[end..].starts_with(['-', '_']);
    (end > first && !goes_on).then(|| at - name.len()..at + 1 + end)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The colour and the attributes (1 bold, 4 italic, 8 underlined) the app gives a group, as the
    /// line `style` of the record has them.
    fn look(group: &str) -> ([usize; 3], usize) {
        match group {
            "default" | "markup.strikethrough" => ([229, 231, 235], 0),
            "markup.strong" => ([229, 231, 235], 1),
            "markup.italic" => ([251, 191, 36], 4),
            "markup.raw" => ([134, 239, 172], 0),
            "markup.link.label" => ([134, 239, 172], 8),
            "markup.link" | "markup.link.url" => ([125, 211, 252], 8),
            other => panic!("{other}"),
        }
    }

    /// Texts with their looks, neighbours of one look joined.
    fn joined<L: PartialEq>(pieces: impl Iterator<Item = (String, L)>) -> Vec<(String, L)> {
        let mut found: Vec<(String, L)> = Vec::new();
        for (text, look) in pieces.filter(|(text, _)| !text.is_empty()) {
            match found.last_mut() {
                Some((before, same)) if *same == look => before.push_str(&text),
                _ => found.push((text, look)),
            }
        }
        found
    }

    /// Compares the tables of `source` with the recorded ones, cell by cell: the texts of a head and
    /// the texts and `looks` of the other cells. Gives the number of tables and of cells, and adds
    /// the cells that differ to `unequal`.
    fn same_cells<L: PartialEq + std::fmt::Debug>(
        source: &str,
        recorded: &[&Json],
        recorded_look: impl Fn(&Json) -> L,
        own_look: impl Fn(&str) -> L,
        unequal: &mut Vec<String>,
    ) -> (usize, usize) {
        let blocks = blocks(source);
        let tables = blocks.iter().filter(|block| block.kind == BlockKind::Table);
        let tables: Vec<Table> = tables
            .map(|block| table(source, block))
            .filter(|table| !table.rows.is_empty())
            .collect();
        if tables.len() != recorded.len() {
            unequal.push(format!("{source:?}: {} tables", tables.len()));
        }
        let mut cells = 0;
        for (found, recorded) in tables.iter().zip(recorded) {
            let found: Vec<&Vec<Cell>> = std::iter::once(&found.head).chain(&found.rows).collect();
            let shape: Vec<usize> = found.iter().map(|row| row.len()).collect();
            let expected: Vec<usize> = (recorded.list().iter())
                .map(|row| row.list().len())
                .collect();
            if shape != expected {
                unequal.push(format!("{source:?}: {shape:?} for {expected:?}"));
                continue;
            }
            for (at, (row, recorded)) in found.iter().zip(recorded.list()).enumerate() {
                for (cell, recorded) in row.iter().zip(recorded.list()) {
                    cells += 1;
                    // The head has one look, which is the view's matter.
                    let look = |look: L| (at > 0).then_some(look);
                    let pieces = cell.pieces.iter();
                    let found =
                        joined(pieces.map(|(text, group)| (text.clone(), look(own_look(group)))));
                    let chunks = recorded.list().iter();
                    let expected = joined(chunks.map(|chunk| {
                        let text = chunk.list()[0].str().to_string();
                        (text, look(recorded_look(chunk)))
                    }));
                    if found != expected {
                        unequal.push(format!("{source:?}\n  {found:?}\n  {expected:?}"));
                    }
                }
            }
        }
        (tables.len(), cells)
    }

    #[test]
    fn every_table_of_the_texts_has_the_recorded_cells() {
        let (mut seen, mut unequal) = ((0, 0), Vec::new());
        for text in texts() {
            let elements = text.get("elements").list().iter();
            let blocks = elements.flat_map(|element| element.get("blocks").list());
            let recorded: Vec<&Json> = blocks
                .map(|block| block.get("cells"))
                .filter(|cells| **cells != Json::Null)
                .collect();
            let (tables, cells) = same_cells(
                text.get("text").str(),
                &recorded,
                |chunk| chunk.list()[1].number(),
                |group| look(group).1,
                &mut unequal,
            );
            seen = (seen.0 + tables, seen.1 + cells);
        }
        let count = unequal.len();
        unequal.truncate(5);
        assert_eq!((seen, count), ((7, 64), 0), "{}", unequal.join("\n"));
    }

    /// The port's own check: a text cut off anywhere gives every table as many cells in each row as in
    /// its head, and no empty piece.
    #[test]
    fn every_beginning_of_a_text_with_tables_has_whole_rows() {
        let record = include_str!("../../../lanes/t18/markdown_cells_probe.out").lines();
        let cases = record.map(|line| Json::read(line.strip_prefix("pane\t").unwrap()));
        let mut tables = 0;
        for text in cases.chain(texts()) {
            let text = text.get("text").str().to_string();
            for (end, _) in text.char_indices() {
                let start = &text[..end];
                for block in blocks(start) {
                    if block.kind != BlockKind::Table {
                        continue;
                    }
                    let table = table(start, &block);
                    tables += 1;
                    for row in std::iter::once(&table.head).chain(&table.rows) {
                        assert_eq!(row.len(), table.head.len(), "{start:?}");
                        let mut pieces = row.iter().flat_map(|cell| &cell.pieces);
                        assert!(pieces.all(|(text, _)| !text.is_empty()), "{start:?}");
                    }
                }
            }
        }
        assert!(tables > 0);
    }

    /// lanes/t18/markdown_cells_probe.out: 63 pieces of source in a cell of the head and in one under
    /// it, and 19 tables of other shapes.
    #[test]
    fn every_mark_in_a_cell_and_every_shape_is_as_recorded() {
        let (mut seen, mut unequal) = ((0, 0, 0), Vec::new());
        let record = include_str!("../../../lanes/t18/markdown_cells_probe.out");
        for line in record.lines() {
            let case = Json::read(line.strip_prefix("pane\t").unwrap());
            let recorded: Vec<&Json> = case.get("tables").list().iter().collect();
            let (tables, cells) = same_cells(
                case.get("text").str(),
                &recorded,
                |chunk| {
                    let color = chunk.list()[1].list();
                    let color = [0, 1, 2].map(|at| color[at].number());
                    (color, chunk.list()[2].number())
                },
                look,
                &mut unequal,
            );
            seen = (seen.0 + 1, seen.1 + tables, seen.2 + cells);
        }
        let count = unequal.len();
        unequal.truncate(5);
        assert_eq!((seen, count), ((82, 83, 331), 0), "{}", unequal.join("\n"));
    }

    /// The kinds of the blocks of lanes/t18/markdown_tail_probe.out: which lines right behind a table
    /// are rows of it. (Its cells are compared where they are drawn, in zc-tui.)
    #[test]
    fn a_table_ends_where_it_was_recorded() {
        let record = include_str!("../../../lanes/t18/markdown_tail_probe.out");
        let mut tables = 0;
        for line in record.lines() {
            let case = Json::read(line.strip_prefix("pane\t").unwrap());
            let text = case.get("key").str();
            let kinds: Vec<&str> = case.get("given").list().iter().map(Json::str).collect();
            let found: Vec<&str> = blocks(text)
                .iter()
                .map(|block| match block.kind {
                    BlockKind::Joined => "paragraph",
                    BlockKind::Table => "table",
                    BlockKind::Quote => "blockquote",
                    BlockKind::Rule => "hr",
                    BlockKind::Code { .. } => "code",
                })
                .collect();
            assert_eq!(found, kinds, "{text:?}");
            tables += kinds.iter().filter(|kind| **kind == "table").count();
        }
        assert_eq!((record.lines().count(), tables), (27, 12));
    }

    /// The other lines that end a table (read in the original's `gfmTable`, not probed).
    #[test]
    fn a_line_that_starts_another_block_ends_a_table_read_not_probed() {
        for line in [
            "", "  ", "# x", "######", "> x", "```", "~~~ js", "---", "* * *", "+ x", "1) x",
            "    x", "<div>",
        ] {
            assert!(ends_table(line), "{line:?}");
        }
        for line in [
            "x",
            "|",
            "#x",
            "####### x",
            "2. x",
            "-x",
            "--",
            "1.x",
            "11. x",
        ] {
            assert!(!ends_table(line), "{line:?}");
        }
    }

    /// A value of the record. This crate has no JSON reader; the record is ASCII, with everything else as
    /// `\u` escapes.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) enum Json {
        Null,
        Bool(bool),
        Number(i64),
        Text(String),
        List(Vec<Json>),
        Object(Vec<(String, Json)>),
    }

    impl Json {
        pub(crate) fn read(line: &str) -> Json {
            let mut at = 0;
            let value = Json::value(line.as_bytes(), &mut at);
            assert_eq!(at, line.len());
            value
        }

        fn value(line: &[u8], at: &mut usize) -> Json {
            let first = line[*at];
            *at += 1;
            match first {
                b'"' => Json::Text(Json::text(line, at)),
                b'[' | b'{' => {
                    let (mut list, mut members) = (Vec::new(), Vec::new());
                    while !matches!(line[*at], b']' | b'}') {
                        if line[*at] == b',' {
                            *at += 1;
                        }
                        if first == b'{' {
                            *at += 1;
                            let name = Json::text(line, at);
                            *at += 1;
                            members.push((name, Json::value(line, at)));
                        } else {
                            list.push(Json::value(line, at));
                        }
                    }
                    *at += 1;
                    if first == b'{' {
                        Json::Object(members)
                    } else {
                        Json::List(list)
                    }
                }
                _ => {
                    let from = *at - 1;
                    while *at < line.len() && !matches!(line[*at], b',' | b']' | b'}') {
                        *at += 1;
                    }
                    match std::str::from_utf8(&line[from..*at]).unwrap() {
                        "null" => Json::Null,
                        "true" => Json::Bool(true),
                        "false" => Json::Bool(false),
                        number => Json::Number(number.parse().unwrap()),
                    }
                }
            }
        }

        fn text(line: &[u8], at: &mut usize) -> String {
            let mut units = Vec::new();
            loop {
                let one = line[*at];
                *at += 1;
                units.push(match one {
                    b'"' => return String::from_utf16(&units).unwrap(),
                    b'\\' => {
                        *at += 1;
                        match line[*at - 1] {
                            b'n' => 10,
                            b'r' => 13,
                            b't' => 9,
                            b'u' => {
                                *at += 4;
                                let hex = std::str::from_utf8(&line[*at - 4..*at]).unwrap();
                                u16::from_str_radix(hex, 16).unwrap()
                            }
                            other => u16::from(other),
                        }
                    }
                    other => u16::from(other),
                });
            }
        }

        pub(crate) fn get(&self, name: &str) -> &Json {
            let Json::Object(members) = self else {
                return &Json::Null;
            };
            let found = members.iter().find(|member| member.0 == name);
            found.map_or(&Json::Null, |member| &member.1)
        }

        pub(crate) fn list(&self) -> &[Json] {
            match self {
                Json::List(list) => list,
                Json::Null => &[],
                other => panic!("{other:?}"),
            }
        }

        pub(crate) fn str(&self) -> &str {
            match self {
                Json::Text(text) => text,
                other => panic!("{other:?}"),
            }
        }

        pub(crate) fn number(&self) -> usize {
            match self {
                Json::Number(number) => usize::try_from(*number).unwrap(),
                other => panic!("{other:?}"),
            }
        }
    }

    /// The `text` lines of the record: one for each text.
    fn texts() -> Vec<Json> {
        let record = include_str!("../../../lanes/t18/markdown_frames_probe.out").lines();
        let lines = record.filter_map(|line| line.strip_prefix("text\t"));
        lines.map(Json::read).collect()
    }

    /// The byte of `text` at a place the original counts in UTF-16 units.
    pub(crate) fn byte_at(text: &str, place: usize) -> usize {
        let mut units = 0;
        for (at, one) in text.char_indices() {
            if units == place {
                return at;
            }
            units += one.len_utf16();
        }
        text.len()
    }

    type Shown = (usize, usize, String, Option<String>, bool, bool);

    /// The recorded answer to `asked`, less what this module leaves out. Ends are compared without the
    /// blanks and line breaks before them, which cannot be seen.
    fn recorded(asked: &Json) -> Vec<Shown> {
        recorded_for(asked.get("content").str(), asked)
    }

    fn recorded_for(text: &str, asked: &Json) -> Vec<Shown> {
        let all: Vec<(Range<usize>, &str, &Json)> = asked
            .get("highlights")
            .list()
            .iter()
            .map(|one| {
                let one = one.list();
                let place = |at: usize| byte_at(text, one[at].number());
                let meta = one.get(3).unwrap_or(&Json::Null);
                (place(0)..place(1), one[2].str(), meta)
            })
            .collect();
        let contains = |at: usize| {
            let holds = |one: &&(Range<usize>, &str, &Json)| {
                *one.2.get("containsInjection") == Json::Bool(true) && one.0.contains(&at)
            };
            all.iter().any(|one| holds(&one))
        };
        let kept = all.iter().filter(|(range, group, meta)| {
            let shown = text[range.clone()].trim();
            let hidden = *meta.get("conceal") != Json::Null;
            // `shouldSuppressInInjection`: never the style of a block inside the inner text.
            let inner = *meta.get("isInjection") == Json::Bool(true);
            !matches!(*group, "spell" | "nospell")
                && !range.is_empty()
                && !(*group == "punctuation.special" && shown.is_empty())
                && !(*group == "markup.raw.block" && !hidden && !inner && contains(range.start))
        });
        let kept = kept.map(|(range, group, meta)| {
            let hidden = match meta.get("conceal") {
                Json::Text(shown) => Some(shown.clone()),
                _ => None,
            };
            let line = *meta.get("concealLines") != Json::Null;
            let inline = *meta.get("isInjection") == Json::Bool(true);
            shown(text, range.clone(), group, hidden, line, inline)
        });
        kept.collect()
    }

    fn shown(
        text: &str,
        range: Range<usize>,
        group: &str,
        hidden: Option<String>,
        line: bool,
        inline: bool,
    ) -> Shown {
        let end = range.start + text[range.clone()].trim_end().len();
        (
            range.start,
            end.max(range.start),
            group.to_string(),
            hidden,
            line,
            inline,
        )
    }

    fn found(text: &str) -> Vec<Shown> {
        let all = highlights(text).into_iter();
        all.map(|one| {
            shown(
                text,
                one.start..one.end,
                one.group,
                one.hidden.map(str::to_string),
                one.hidden_line,
                one.inline,
            )
        })
        .collect()
    }

    /// Short texts: every heading mark and the other single marks with little or nothing behind them.
    #[test]
    fn short_texts_have_the_recorded_highlights() {
        let record = include_str!("../../../lanes/t18/markdown_short_probe.out").lines();
        let lines = record.filter_map(|line| line.strip_prefix("text\t"));
        let (mut texts, mut spans, mut differ) = (0, 0, Vec::new());
        for line in lines.map(Json::read) {
            let text = line.get("text").str();
            let expected = recorded_for(text, &line);
            texts += 1;
            spans += expected.len();
            let found = found(text);
            if found != expected {
                differ.push((text.to_string(), expected, found));
            }
        }
        // Never asked as joined text: a rule and an open fence are blocks of their own, blanks alone
        // are no block.
        let known = ["    ", "\t", "---", "***", "___", "~~~"];
        let (pinned, new): (Vec<_>, Vec<_>) = differ
            .iter()
            .partition(|one| known.contains(&one.0.as_str()));
        let first = &new[..new.len().min(5)];
        assert!(new.is_empty(), "{} differ, first {first:?}", new.len());
        assert_eq!((texts, spans, pinned.len()), (506, 1065, known.len()));
    }

    /// Code inside a list or the text of a quote: which info strings have a parser there, where the
    /// code starts and ends, code of several lines, Markdown inside Markdown. The blanks before the mark
    /// of a list or a quote, which cannot be seen, are not compared.
    #[test]
    fn code_inside_texts_has_the_recorded_highlights() {
        let record = include_str!("../../../lanes/t18/markdown_inside_probe.out").lines();
        let (mut texts, mut spans, mut differ) = (0, 0, Vec::new());
        for line in record {
            let one = Json::read(line.strip_prefix("text\t").unwrap());
            let text = one.get("text").str();
            let bare = |all: Vec<Shown>| -> Vec<Shown> {
                let from = |mut one: Shown| {
                    if matches!(one.2.as_str(), "markup.list" | "punctuation.special") {
                        let shown = &text[one.0..one.1];
                        one.0 += shown.len() - shown.trim_start().len();
                    }
                    one
                };
                all.into_iter().map(from).collect()
            };
            let (found, expected) = (bare(found(text)), bare(recorded_for(text, &one)));
            texts += 1;
            spans += expected.len();
            if found != expected {
                let missing = expected.iter().find(|one| !found.contains(one));
                let over = found.iter().find(|one| !expected.contains(one));
                differ.push(format!("{text:?}: without {missing:?}, with {over:?}"));
            }
        }
        let count = differ.len();
        differ.truncate(5);
        assert_eq!((texts, spans, count), (56, 721, 0), "{}", differ.join("\n"));
    }

    /// Compares the highlights of every part of the text `key` with the record.
    fn same_highlights(key: &str) -> usize {
        let texts = texts();
        let text = texts.iter().find(|one| one.get("key").str() == key);
        let asked = text.unwrap().get("asked").list().iter();
        let parts = asked.map(|asked| {
            let expected = recorded(asked);
            assert_eq!(found(asked.get("content").str()), expected, "{key}");
            expected.len()
        });
        parts.sum()
    }

    #[test]
    fn every_text_has_the_recorded_blocks() {
        let (mut texts_seen, mut blocks_seen, mut unequal) = (0, 0, Vec::new());
        for one in texts() {
            texts_seen += 1;
            let source = one.get("text").str();
            let source = unix_breaks(source);
            let mut expected = Vec::new();
            for block in one
                .get("elements")
                .list()
                .iter()
                .flat_map(|element| element.get("blocks").list())
            {
                blocks_seen += 1;
                let kind = block.get("kind").str().to_string();
                // The one text with other line breaks has no place in the record.
                let start = match block.get("start") {
                    Json::Number(-1) => 0,
                    start => byte_at(&source, start.number()),
                };
                let given = match block.get("given") {
                    Json::Text(given) => given.clone(),
                    _ => String::new(),
                };
                expected.push((kind, start, given));
            }
            let found: Vec<(String, usize, String)> = blocks(&source)
                .into_iter()
                .map(|block| {
                    // The record has no source for a table that is drawn as one.
                    let drawn = expected
                        .iter()
                        .any(|one| one.0 == "table" && one.2.is_empty());
                    let (kind, text) = match block.kind {
                        BlockKind::Joined => ("joined", block.text),
                        BlockKind::Quote => ("blockquote", block.text),
                        BlockKind::Code { .. } => ("code", block.text),
                        BlockKind::Rule => ("hr", block.text),
                        BlockKind::Table if drawn => ("table", String::new()),
                        BlockKind::Table => ("table", block.text),
                    };
                    (kind.to_string(), block.start, text)
                })
                .collect();
            if found != expected {
                unequal.push(format!(
                    "{}: {found:?} for {expected:?}",
                    one.get("key").str()
                ));
            }
        }
        let count = unequal.len();
        unequal.truncate(5);
        let seen = (texts_seen, blocks_seen, count);
        assert_eq!(seen, (59, 87, 0), "{}", unequal.join("\n"));
    }

    #[test]
    fn every_text_has_the_recorded_highlights() {
        let (mut texts_seen, mut parts, mut spans, mut unequal) = (0, 0, 0, Vec::new());
        for one in texts() {
            texts_seen += 1;
            for asked in one.get("asked").list() {
                if asked.get("filetype").str() != "markdown" {
                    continue;
                }
                parts += 1;
                let text = asked.get("content").str();
                let (found, expected) = (found(text), recorded(asked));
                spans += expected.len();
                if found != expected {
                    let first = found.iter().zip(&expected).position(|(a, b)| a != b);
                    let at = first.unwrap_or(found.len().min(expected.len()));
                    let key = one.get("key").str();
                    unequal.push(format!(
                        "{key}, {at}: {:?} for {:?}",
                        found.get(at),
                        expected.get(at)
                    ));
                }
            }
        }
        let count = unequal.len();
        unequal.truncate(5);
        let seen = (texts_seen, parts, spans, count);
        assert_eq!(seen, (59, 63, 338, 0), "{}", unequal.join("\n"));
    }

    /// The answers to the texts of the `script` lines, which grow and are cut in the middle of marks.
    #[test]
    fn texts_that_grow_have_the_recorded_highlights() {
        let (mut parts, mut spans, mut unequal) = (0, 0, Vec::new());
        let record = include_str!("../../../lanes/t18/markdown_frames_probe.out").lines();
        for line in record.filter_map(|line| line.strip_prefix("script\t")) {
            for asked in Json::read(line).get("asked").list() {
                if asked.get("filetype").str() != "markdown" {
                    continue;
                }
                let text = asked.get("content").str();
                let (found, expected) = (found(text), recorded(asked));
                parts += 1;
                spans += expected.len();
                if found != expected {
                    unequal.push(format!("{text:?}: {found:?} for {expected:?}"));
                }
            }
        }
        let count = unequal.len();
        unequal.truncate(5);
        assert_eq!((parts, spans, count), (24, 84, 0), "{}", unequal.join("\n"));
    }

    /// A text that streams is cut anywhere: no cut makes the scanner fail or leave the text.
    #[test]
    fn every_beginning_of_every_text_has_its_spans_in_the_text() {
        let mut cuts = 0;
        for one in texts() {
            let source = unix_breaks(one.get("text").str()).into_owned();
            for (end, _) in source.char_indices() {
                cuts += 1;
                let text = &source[..end];
                for block in blocks(text) {
                    assert!(text.get(block.start..block.end).is_some(), "{block:?}");
                    for found in highlights(&block.text) {
                        let part = block.text.get(found.start..found.end);
                        assert!(part.is_some(), "{found:?} in {:?}", block.text);
                    }
                }
            }
        }
        assert_eq!(cuts, 4756);
    }

    #[test]
    fn a_label_without_a_definition_is_a_link() {
        assert_eq!(same_highlights("reference links"), 20);
    }

    #[test]
    fn a_label_among_punctuation_is_a_link() {
        assert_eq!(same_highlights("digits and punctuation"), 3);
    }

    #[test]
    fn a_link_that_is_never_closed_is_a_label() {
        assert_eq!(same_highlights("never closed"), 3);
    }

    #[test]
    fn the_signs_that_close_a_heading_stay() {
        assert_eq!(same_highlights("headings with marks"), 12);
    }

    #[test]
    fn a_backslash_before_a_mark_stays() {
        assert_eq!(same_highlights("escaped marks"), 10);
    }

    #[test]
    fn only_the_originals_entities_are_replaced() {
        assert_eq!(same_highlights("entities"), 7);
    }
}
