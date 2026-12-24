//! Port of `apps/zcode-cli/packages/tui/src/app-shiki-diff-view.tsx`: a patch with line numbers,
//! in one column or side by side, its code coloured.
//!
//! NOT HERE: the colours themselves come from `app_shiki_highlighter`, whose tokenizer the host
//! has to supply; without one every line stays in the text colour, as after a failure of the
//! original's library.
//!
//! Differences: the component is [`ShikiDiffView`]. Its effect is [`ShikiDiffView::update`], which
//! gives a [`ShikiDiffHighlightJob`] when the patch, the file or the theme changed (compared by
//! value); the host runs the job on a thread of its own, since it blocks, and hands its answer to
//! [`ShikiDiffView::settle`]. The element tree is a [`ShikiDiffElement`], drawn by
//! [`shiki_diff_node`]: a column over the full width, two columns in from the left. Colours stay `#rrggbb` texts, so `rgba` and its cache
//! have no counterpart.

use std::collections::HashMap;
use std::sync::Arc;

use zc_rt::CancelToken;
use zc_term::cell::Style;
use zc_term::node::{Edges, Node, Size};
use zc_term::wrap::{Span, WrapMode};

use crate::app_model::{ToolResultDisplayHunk, ToolResultDisplayTone};
use crate::app_shiki_highlighter::{
    ShikiHighlightInput, ShikiHighlightLines, ShikiHighlightSegment, ShikiHighlighting,
};
use crate::theme::active_tui_theme;
use crate::theme::legacy_palette::{background, foreground};
use crate::theme::types::TuiThemeTokens;

const SPLIT_DIFF_WIDTH_BREAKPOINT: usize = 120;
const LINE_NUMBER_WIDTH: usize = 4;
const SHIKI_FONT_STYLE_ITALIC: i32 = 1;
const SHIKI_FONT_STYLE_BOLD: i32 = 2;
const SHIKI_FONT_STYLE_UNDERLINE: i32 = 4;
const SHIKI_FONT_STYLE_STRIKETHROUGH: i32 = 8;
/// The attribute bit of bold text (`OPENTUI_BOLD_ATTRIBUTE`).
pub const OPENTUI_BOLD_ATTRIBUTE: u32 = 1;
/// The attribute bit of italic text.
pub const OPENTUI_ITALIC_ATTRIBUTE: u32 = 4;
/// The attribute bit of underlined text.
pub const OPENTUI_UNDERLINE_ATTRIBUTE: u32 = 8;
/// The attribute bit of struck text.
pub const OPENTUI_STRIKETHROUGH_ATTRIBUTE: u32 = 128;
/// The columns between the call's left edge and the patch (`paddingLeft`).
const DIFF_INDENT: u16 = 2;
/// The colour the original's renderer gives a text without one.
pub(crate) const DEFAULT_TEXT_COLOR: &str = "#ffffff";
/// The last row of a patch that was cut.
const DIFF_TRUNCATED_TEXT: &str = "    ... diff truncated";

/// `DiffMarker`: what a line of a patch begins with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiffMarker {
    /// `+`.
    Added,
    /// `-`.
    Removed,
    /// A blank, or none of the others.
    Context,
}

impl DiffMarker {
    /// The original's character.
    pub fn as_str(self) -> &'static str {
        match self {
            DiffMarker::Added => "+",
            DiffMarker::Removed => "-",
            DiffMarker::Context => " ",
        }
    }
}

/// `ShikiDiffViewMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShikiDiffViewMode {
    /// `split`: old lines to the left, new ones to the right.
    Split,
    /// `unified`: one column.
    Unified,
}

impl ShikiDiffViewMode {
    /// The original's word.
    pub fn as_str(self) -> &'static str {
        match self {
            ShikiDiffViewMode::Split => "split",
            ShikiDiffViewMode::Unified => "unified",
        }
    }
}

/// `DiffDisplayRow`: a line of a patch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffDisplayRow {
    /// The line without its marker.
    pub content: String,
    /// Hunk and line, `0:3`.
    pub id: String,
    /// The marker.
    pub marker: DiffMarker,
    /// Its number in the new file, when it is there.
    pub new_line: Option<i64>,
    /// Its number in the old file, when it is there.
    pub old_line: Option<i64>,
    /// Addition, deletion or context.
    pub tone: ToolResultDisplayTone,
}

/// `SplitDiffRow`: two lines side by side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitDiffRow<'a> {
    /// The ids of both, `empty` for none; of a context line its own.
    pub id: String,
    /// The old line.
    pub left: Option<&'a DiffDisplayRow>,
    /// The new line.
    pub right: Option<&'a DiffDisplayRow>,
}

/// The props of `ShikiDiffView`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShikiDiffViewProps<'a> {
    /// `filePath`.
    pub file_path: Option<&'a str>,
    /// `structuredPatch`.
    pub structured_patch: &'a [ToolResultDisplayHunk],
    /// `terminalWidth`.
    pub terminal_width: usize,
    /// `truncated`.
    pub truncated: bool,
    /// `view`; by the width when not given.
    pub view: Option<ShikiDiffViewMode>,
}

/// A piece of a row in one style (`TextChunk`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffTextChunk {
    /// The text.
    pub text: String,
    /// The colour.
    pub fg: String,
    /// The background.
    pub bg: &'static str,
    /// Bits of the `OPENTUI_*_ATTRIBUTE` constants.
    pub attributes: u32,
}

impl DiffTextChunk {
    /// `style` with the attributes of the piece.
    fn attributes_on(&self, style: Style) -> Style {
        [
            (OPENTUI_BOLD_ATTRIBUTE, Style::bold as fn(Style) -> Style),
            (OPENTUI_ITALIC_ATTRIBUTE, Style::italic),
            (OPENTUI_UNDERLINE_ATTRIBUTE, Style::underline),
            (OPENTUI_STRIKETHROUGH_ATTRIBUTE, Style::strike),
        ]
        .into_iter()
        .filter(|(bit, _)| self.attributes & bit != 0)
        .fold(style, |style, (_, on)| on(style))
    }
}

/// A row, or one of the two cells of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffTextRow {
    /// The line number with the marker, then the code.
    pub content: Vec<DiffTextChunk>,
    /// The background behind the rest of the row.
    pub bg: &'static str,
}

/// The rows of the view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShikiDiffRows {
    /// Rows over the full width, wrapped at words.
    Unified(Vec<DiffTextRow>),
    /// Rows of two cells, each half the width, cut and not wrapped.
    Split(Vec<[DiffTextRow; 2]>),
}

/// The last row of a cut patch, over the full width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffTruncatedRow {
    /// The text.
    pub text: &'static str,
    /// Its colour.
    pub fg: &'static str,
}

/// What `ShikiDiffView` draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShikiDiffElement {
    /// The rows of the patch.
    pub rows: ShikiDiffRows,
    /// The row that says that the patch was cut.
    pub truncated: Option<DiffTruncatedRow>,
}

/// The effect's dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HighlightedPatch {
    rows: Vec<DiffDisplayRow>,
    input: ShikiHighlightInput,
}

/// The lines of a patch, to be coloured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShikiDiffHighlightJob {
    input: ShikiHighlightInput,
    serial: u64,
}

impl ShikiDiffHighlightJob {
    /// Asks for the colours (blocks).
    pub fn run(
        &self,
        highlighting: &Arc<ShikiHighlighting>,
        cancel: &CancelToken,
    ) -> Option<Arc<ShikiHighlightLines>> {
        highlighting.highlight_shiki_code_lines(&self.input, cancel)
    }
}

/// `ShikiDiffView`: the colours of the patch it shows.
#[derive(Debug, Clone, Default)]
pub struct ShikiDiffView {
    current: Option<HighlightedPatch>,
    serial: u64,
    /// `highlightState`: only ever the colours of the current patch.
    segments_by_row: Option<Arc<ShikiHighlightLines>>,
}

impl ShikiDiffView {
    /// The effect: when the patch, the file or the theme is another one, its colours are gone and
    /// the new ones are to be asked for.
    pub fn update(&mut self, props: &ShikiDiffViewProps<'_>) -> Option<ShikiDiffHighlightJob> {
        let rows = build_diff_rows(props.structured_patch);
        let input = ShikiHighlightInput {
            file_path: props.file_path.map(str::to_string),
            lines: rows.iter().map(|row| row.content.clone()).collect(),
            mode: active_tui_theme(None).mode,
        };
        let next = HighlightedPatch { rows, input };
        if self.current.as_ref() == Some(&next) {
            return None;
        }
        self.serial += 1;
        self.segments_by_row = None;
        let job = ShikiDiffHighlightJob {
            input: next.input.clone(),
            serial: self.serial,
        };
        self.current = Some(next);
        Some(job)
    }

    /// The answer of `job`; that of a former patch, or of a view that stood in this one's place
    /// before, and a failure change nothing.
    pub fn settle(
        &mut self,
        job: &ShikiDiffHighlightJob,
        segments_by_row: Option<Arc<ShikiHighlightLines>>,
    ) {
        let current = self.current.as_ref().map(|patch| &patch.input);
        let asked = job.serial == self.serial && current == Some(&job.input);
        if asked && segments_by_row.is_some() {
            self.segments_by_row = segments_by_row;
        }
    }

    /// What is drawn, after [`ShikiDiffView::update`] with the same props.
    pub fn view(&self, props: &ShikiDiffViewProps<'_>) -> ShikiDiffElement {
        let theme = active_tui_theme(None);
        let rows = build_diff_rows(props.structured_patch);
        let segments_by_row = self.segments_by_row.as_deref().map(Vec::as_slice);
        let view = props
            .view
            .unwrap_or_else(|| diff_view_for_width(props.terminal_width));
        ShikiDiffElement {
            rows: match view {
                ShikiDiffViewMode::Split => ShikiDiffRows::Split(split_rows_to_nodes(
                    &build_split_diff_rows(&rows),
                    &rows,
                    segments_by_row,
                    theme,
                )),
                ShikiDiffViewMode::Unified => {
                    ShikiDiffRows::Unified(unified_rows_to_nodes(&rows, segments_by_row, theme))
                }
            },
            truncated: props.truncated.then_some(DiffTruncatedRow {
                text: DIFF_TRUNCATED_TEXT,
                fg: theme.diff_line_number,
            }),
        }
    }
}

/// The element tree of the view. The background of a row lies under its text alone, as the
/// original's renderer paints it, though the row spans the width.
pub fn shiki_diff_node(view: &ShikiDiffElement) -> Node {
    let mut children: Vec<Node> = match &view.rows {
        ShikiDiffRows::Unified(rows) => rows.iter().map(row_node).collect(),
        ShikiDiffRows::Split(rows) => rows
            .iter()
            .map(|cells| Node::row(cells.iter().map(split_cell_node).collect()))
            .collect(),
    };
    let truncated = view.truncated.as_ref();
    children.extend(truncated.map(|row| Node::label(row.text, foreground(row.fg))));
    let mut indent = Edges::NONE;
    indent.left = DIFF_INDENT;
    Node::column(children).padding(indent)
}

/// The text of a row: the number with its marker and the code in one, wrapped by words.
fn row_node(row: &DiffTextRow) -> Node {
    let content = row.content.iter().map(|chunk| {
        let style = foreground(&chunk.fg).patch(background(chunk.bg));
        Span::new(chunk.text.as_str(), chunk.attributes_on(style))
    });
    Node::text(content.collect())
}

/// `splitCellNode`: half of a row, cut in the middle. The dots have the style of the text, not that
/// of a piece: its background and the renderer's own text colour.
fn split_cell_node(row: &DiffTextRow) -> Node {
    row_node(row)
        .width(Size::Percent(50))
        .wrap(WrapMode::NoWrap)
        .ellipsis(true)
        .dots(foreground(DEFAULT_TEXT_COLOR).patch(background(row.bg)))
}

/// `diffViewForWidth`: side by side on a terminal of more than 120 columns.
pub fn diff_view_for_width(terminal_width: usize) -> ShikiDiffViewMode {
    if terminal_width > SPLIT_DIFF_WIDTH_BREAKPOINT {
        ShikiDiffViewMode::Split
    } else {
        ShikiDiffViewMode::Unified
    }
}

/// `buildDiffRows`: the lines of all hunks with their numbers.
pub fn build_diff_rows(hunks: &[ToolResultDisplayHunk]) -> Vec<DiffDisplayRow> {
    let mut rows = Vec::new();
    for (hunk_index, hunk) in hunks.iter().enumerate() {
        let mut old_line = hunk.old_start;
        let mut new_line = hunk.new_start;
        for (line_index, raw_line) in hunk.lines.iter().enumerate() {
            let (marker, content) = diff_marker_and_content(raw_line);
            rows.push(DiffDisplayRow {
                content: content.to_string(),
                id: format!("{hunk_index}:{line_index}"),
                marker,
                new_line: (marker != DiffMarker::Removed).then_some(new_line),
                old_line: (marker != DiffMarker::Added).then_some(old_line),
                tone: tone_for_marker(marker),
            });
            if marker != DiffMarker::Added {
                old_line += 1;
            }
            if marker != DiffMarker::Removed {
                new_line += 1;
            }
        }
    }
    rows
}

/// `buildSplitDiffRows`: a context line stands on both sides; of a run of changes the first
/// deletion stands beside the first addition, and so on.
pub fn build_split_diff_rows(rows: &[DiffDisplayRow]) -> Vec<SplitDiffRow<'_>> {
    let mut split_rows = Vec::new();
    let mut index = 0;
    while let Some(current) = rows.get(index) {
        if current.marker == DiffMarker::Context {
            split_rows.push(SplitDiffRow {
                id: current.id.clone(),
                left: Some(current),
                right: Some(current),
            });
            index += 1;
            continue;
        }
        let changed = rows[index..]
            .iter()
            .take_while(|row| row.marker != DiffMarker::Context);
        let (deleted, added): (Vec<_>, Vec<_>) =
            changed.partition(|row| row.marker == DiffMarker::Removed);
        index += deleted.len() + added.len();
        for pair_index in 0..deleted.len().max(added.len()) {
            let left = deleted.get(pair_index).copied();
            let right = added.get(pair_index).copied();
            let id = |row: Option<&DiffDisplayRow>| {
                row.map_or_else(|| "empty".to_string(), |row| row.id.clone())
            };
            split_rows.push(SplitDiffRow {
                id: format!("{}:{}", id(left), id(right)),
                left,
                right,
            });
        }
    }
    split_rows
}

/// `unifiedRowsToNodes`.
fn unified_rows_to_nodes(
    rows: &[DiffDisplayRow],
    segments_by_row: Option<&[Vec<ShikiHighlightSegment>]>,
    theme: &TuiThemeTokens,
) -> Vec<DiffTextRow> {
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let segments = segments_by_row.and_then(|all| all.get(index));
            row_to_styled_text(Some(row), segments.map(Vec::as_slice), Side::Unified, theme)
        })
        .collect()
}

/// `splitRowsToNodes`.
fn split_rows_to_nodes(
    rows: &[SplitDiffRow<'_>],
    source_rows: &[DiffDisplayRow],
    segments_by_row: Option<&[Vec<ShikiHighlightSegment>]>,
    theme: &TuiThemeTokens,
) -> Vec<[DiffTextRow; 2]> {
    let index_by_id: HashMap<&str, usize> = source_rows
        .iter()
        .enumerate()
        .map(|(index, row)| (row.id.as_str(), index))
        .collect();
    let cell = |row: Option<&DiffDisplayRow>, side: Side| {
        let segments = row.and_then(|row| {
            let index = index_by_id.get(row.id.as_str())?;
            segments_by_row?.get(*index).map(Vec::as_slice)
        });
        row_to_styled_text(row, segments, side, theme)
    };
    rows.iter()
        .map(|row| [cell(row.left, Side::Left), cell(row.right, Side::Right)])
        .collect()
}

/// Where a line stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Unified,
}

/// `rowToStyledText`, with the background of its text node.
fn row_to_styled_text(
    row: Option<&DiffDisplayRow>,
    segments: Option<&[ShikiHighlightSegment]>,
    side: Side,
    theme: &TuiThemeTokens,
) -> DiffTextRow {
    let tone = row.map_or(ToolResultDisplayTone::Context, |row| row.tone);
    let bg = background_for_tone(tone, theme);
    let mut content = vec![DiffTextChunk {
        text: gutter_text(row, side),
        fg: theme.diff_line_number.to_string(),
        bg: gutter_background_for_tone(tone, theme),
        attributes: 0,
    }];
    // `highlightChunks`: a line without pieces is one piece in the text colour.
    match segments {
        Some(segments) if !segments.is_empty() => {
            content.extend(segments.iter().map(|segment| DiffTextChunk {
                text: segment.text.clone(),
                fg: segment.color.as_deref().unwrap_or(theme.text).to_string(),
                bg,
                attributes: opentui_attributes_from_shiki(segment.font_style),
            }));
        }
        _ => content.push(DiffTextChunk {
            text: row.map(|row| row.content.clone()).unwrap_or_default(),
            fg: theme.text.to_string(),
            bg,
            attributes: 0,
        }),
    }
    DiffTextRow { content, bg }
}

/// `gutterText`: the line number, the marker and a blank.
fn gutter_text(row: Option<&DiffDisplayRow>, side: Side) -> String {
    let Some(row) = row else {
        return " ".repeat(LINE_NUMBER_WIDTH + 3);
    };
    let line_number = match (side, row.marker) {
        (Side::Left, _) => row.old_line,
        (Side::Right, _) | (Side::Unified, DiffMarker::Added) => row.new_line,
        (Side::Unified, _) => row.old_line,
    };
    let number = line_number
        .map(|number| number.to_string())
        .unwrap_or_default();
    // `markerForSplitSide`: a side shows its own marker only.
    let marker = match (side, row.marker) {
        (Side::Left, DiffMarker::Added) | (Side::Right, DiffMarker::Removed) => DiffMarker::Context,
        (_, marker) => marker,
    };
    format!("{number:>LINE_NUMBER_WIDTH$} {} ", marker.as_str())
}

/// `diffMarker` and `diffContent`.
fn diff_marker_and_content(raw_line: &str) -> (DiffMarker, &str) {
    if let Some(content) = raw_line.strip_prefix('+') {
        (DiffMarker::Added, content)
    } else if let Some(content) = raw_line.strip_prefix('-') {
        (DiffMarker::Removed, content)
    } else {
        let content = raw_line.strip_prefix(' ').unwrap_or(raw_line);
        (DiffMarker::Context, content)
    }
}

fn tone_for_marker(marker: DiffMarker) -> ToolResultDisplayTone {
    match marker {
        DiffMarker::Added => ToolResultDisplayTone::Addition,
        DiffMarker::Removed => ToolResultDisplayTone::Deletion,
        DiffMarker::Context => ToolResultDisplayTone::Context,
    }
}

fn background_for_tone(tone: ToolResultDisplayTone, theme: &TuiThemeTokens) -> &'static str {
    match tone {
        ToolResultDisplayTone::Addition => theme.diff_added_bg,
        ToolResultDisplayTone::Deletion => theme.diff_removed_bg,
        _ => theme.diff_context_bg,
    }
}

fn gutter_background_for_tone(tone: ToolResultDisplayTone, theme: &TuiThemeTokens) -> &'static str {
    match tone {
        ToolResultDisplayTone::Addition => theme.diff_added_line_number_bg,
        ToolResultDisplayTone::Deletion => theme.diff_removed_line_number_bg,
        _ => theme.diff_context_bg,
    }
}

/// `opentuiAttributesFromShiki`.
fn opentui_attributes_from_shiki(font_style: Option<i32>) -> u32 {
    let font_style = font_style.unwrap_or(0);
    [
        (SHIKI_FONT_STYLE_BOLD, OPENTUI_BOLD_ATTRIBUTE),
        (SHIKI_FONT_STYLE_ITALIC, OPENTUI_ITALIC_ATTRIBUTE),
        (SHIKI_FONT_STYLE_UNDERLINE, OPENTUI_UNDERLINE_ATTRIBUTE),
        (
            SHIKI_FONT_STYLE_STRIKETHROUGH,
            OPENTUI_STRIKETHROUGH_ATTRIBUTE,
        ),
    ]
    .into_iter()
    .filter(|(style, _)| font_style & style != 0)
    .fold(0, |attributes, (_, attribute)| attributes | attribute)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_shiki_highlighter::tests::ScriptedLibrary;
    use crate::theme::types::TuiThemeMode;

    fn patch(value: &Value) -> Vec<ToolResultDisplayHunk> {
        serde_json::from_value(value.clone()).unwrap()
    }

    fn row_value(row: &DiffDisplayRow) -> Value {
        let mut value = json!({
            "content": row.content,
            "id": row.id,
            "marker": row.marker.as_str(),
            "tone": row.tone
        });
        if let Some(line) = row.new_line {
            value["newLine"] = json!(line);
        }
        if let Some(line) = row.old_line {
            value["oldLine"] = json!(line);
        }
        value
    }

    fn chunks(row: &DiffTextRow) -> Value {
        row.content
            .iter()
            .map(|one| json!([one.text, one.fg, one.bg, one.attributes]))
            .collect()
    }

    /// The view as the records write it.
    fn tree(view: &ShikiDiffElement) -> Value {
        let mut rows: Vec<Value> = match &view.rows {
            ShikiDiffRows::Unified(rows) => rows
                .iter()
                .map(|row| {
                    let style = json!({"bg": row.bg, "width": "100%"});
                    json!([
                        "text",
                        {"style": style, "wrapMode": "word", "content": chunks(row)},
                        []
                    ])
                })
                .collect(),
            ShikiDiffRows::Split(rows) => rows
                .iter()
                .map(|cells| {
                    let cells = cells.each_ref().map(|cell| {
                        let style = json!({"bg": cell.bg, "width": "50%"});
                        json!([
                            "text",
                            {
                                "style": style,
                                "truncate": true,
                                "wrapMode": "none",
                                "content": chunks(cell)
                            },
                            []
                        ])
                    });
                    json!(["box", {"style": {"flexDirection": "row", "width": "100%"}}, cells])
                })
                .collect(),
        };
        if let Some(row) = &view.truncated {
            let style = json!({"fg": row.fg, "width": "100%"});
            rows.push(json!(["text", {"style": style}, [row.text]]));
        }
        let style = json!({"flexDirection": "column", "paddingLeft": 2, "width": "100%"});
        json!([["box", {"style": style}, rows]])
    }

    #[test]
    fn the_rows_of_a_patch_are_the_recorded_ones() {
        let records = components_record("diffRows");
        assert_eq!(records.len(), 3);
        for record in records {
            let rows = build_diff_rows(&patch(&record["patch"]));
            let values: Vec<Value> = rows.iter().map(row_value).collect();
            assert_eq!(json!(values), record["rows"]);
            let split: Vec<Value> = build_split_diff_rows(&rows)
                .iter()
                .map(|row| {
                    let mut value = json!({"id": row.id});
                    if let Some(left) = row.left {
                        value["left"] = row_value(left);
                    }
                    if let Some(right) = row.right {
                        value["right"] = row_value(right);
                    }
                    value
                })
                .collect();
            assert_eq!(json!(split), record["split"]);
        }
    }

    /// A terminal has whole columns here; the record's 120.5 is the first width above 120.
    #[test]
    fn the_width_chooses_the_recorded_view() {
        let records = components_record("diffViewForWidth");
        assert_eq!(records.len(), 6);
        for record in records {
            let width = record["width"].as_f64().unwrap().ceil() as usize;
            assert_eq!(diff_view_for_width(width).as_str(), record["view"]);
        }
    }

    /// The theme is one for the process, so a view is drawn here with the record's theme passed
    /// to the functions below [`ShikiDiffView::view`].
    #[test]
    fn a_patch_is_drawn_as_recorded() {
        let records = components_record("diffView");
        assert_eq!(records.len(), 33);
        for record in records {
            let theme = active_tui_theme(Some(if record["mode"] == "light" {
                TuiThemeMode::Light
            } else {
                TuiThemeMode::Dark
            }));
            let rows = build_diff_rows(&patch(&record["patch"]));
            let library = ScriptedLibrary::default();
            if record["works"] == false {
                library.begin(vec!["create fails".to_string()]);
            }
            let highlighting = Arc::new(ShikiHighlighting::new(Arc::new(library)));
            let colours = highlighting.highlight_shiki_code_lines(
                &ShikiHighlightInput {
                    file_path: Some("a.rs".to_string()),
                    lines: rows.iter().map(|row| row.content.clone()).collect(),
                    mode: theme.mode,
                },
                &CancelToken::new(),
            );
            assert_eq!(json!(colours.is_some()), record["works"]);
            let width = record["terminalWidth"].as_u64().unwrap() as usize;
            let split = match record["view"].as_str() {
                Some(view) => view == "split",
                None => diff_view_for_width(width) == ShikiDiffViewMode::Split,
            };
            let draw = |colours: Option<&[Vec<ShikiHighlightSegment>]>| {
                tree(&ShikiDiffElement {
                    rows: if split {
                        let pairs = build_split_diff_rows(&rows);
                        ShikiDiffRows::Split(split_rows_to_nodes(&pairs, &rows, colours, theme))
                    } else {
                        ShikiDiffRows::Unified(unified_rows_to_nodes(&rows, colours, theme))
                    },
                    truncated: (record["truncated"] == true).then_some(DiffTruncatedRow {
                        text: DIFF_TRUNCATED_TEXT,
                        fg: theme.diff_line_number,
                    }),
                })
            };
            let after = draw(colours.as_deref().map(Vec::as_slice));
            assert_eq!(after, record["after"]);
            let first = draw(None);
            if record["first"] == "same" {
                assert_eq!(first, after);
            } else {
                assert_eq!(first, record["first"]);
            }
        }
    }

    #[test]
    fn colours_of_a_former_patch_are_never_shown() {
        let views = components_record("diffView");
        let patch_named = |name: &str| {
            let record = views.iter().find(|one| one["name"] == name).unwrap();
            patch(&record["patch"])
        };
        let (change, hunks) = (patch_named("change"), patch_named("hunks"));
        let library = ScriptedLibrary::default();
        let highlighting = Arc::new(ShikiHighlighting::new(Arc::new(library.clone())));
        let mut view = ShikiDiffView::default();
        let mut late = None;
        let records = components_record("diffViewScript");
        let rows = records[0]["rows"].as_array().unwrap();
        assert_eq!((records.len(), rows.len()), (1, 6));
        for row in rows {
            let step = row["step"].as_str().unwrap();
            let props = ShikiDiffViewProps {
                file_path: Some(if step == "another file" {
                    "b.unknown"
                } else {
                    "a.rs"
                }),
                structured_patch: if step.starts_with("hunks") {
                    &hunks
                } else {
                    &change
                },
                terminal_width: 80,
                truncated: false,
                view: None,
            };
            let coloured =
                |view: &ShikiDiffView| tree(&view.view(&props)).to_string().contains("#112233");
            let job = view.update(&props);
            assert_eq!(coloured(&view), row["before"], "{step}");
            // The answer for the patch that was not waited for comes after its successor's start.
            if let Some(job) = late.take() {
                let answer = ShikiDiffHighlightJob::run(&job, &highlighting, &CancelToken::new());
                assert!(answer.is_some());
                view.settle(&job, answer);
                assert!(!coloured(&view), "{step}");
            }
            library.begin(Vec::new());
            if step == "hunks, not waited for" {
                late = job;
            } else if let Some(job) = job {
                let answer = job.run(&highlighting, &CancelToken::new());
                view.settle(&job, answer);
            }
            assert_eq!(coloured(&view), row["after"], "{step}");
            let asked: Vec<Value> = library
                .calls()
                .into_iter()
                .filter(|call| call[0] == "tokens")
                .map(|call| call[1].clone())
                .collect();
            assert_eq!(json!(asked), row["asked"], "{step}");
        }
    }
}
