//! Port of `apps/zcode-cli/packages/tui/src/app-tool-components.tsx`: how one tool call is drawn.
//!
//! The React component is [`tool_transcript_part_view`]: its rows, each a text with the palette
//! role it is drawn in, and in their midst the diff view of a structured patch
//! ([`crate::app_shiki_diff_view`]); one empty row stands above (`marginTop: 1`).
//!
//! The screen of `polybius chat` does not draw the diff view yet: [`tool_transcript_part_rows`]
//! and [`screen_tool_part_rows`] are its rows, with the patch as its display lines. Both go when
//! the screen draws [`tool_transcript_part_view`].
//!
//! Deviation ordered by the user (BRIEF-24, 2026-12-02): the screen draws the rows of the tools
//! of [`shows_full_output`] (Bash, TaskOutput) with [`screen_tool_part_rows`], which puts EVERY
//! line of the part's output under `output:`, wrapped by cluster to the width with the output
//! indent on each continuation row, blank lines kept. The original's component
//! ([`tool_transcript_part_rows`], [`restored_output_lines`]) shows the first eight lines, each
//! cut to the width with `...`, blank ones dropped, then `[truncated N lines]`, and offers no key
//! or click to unfold them (lanes/t3/bash_output_probe.ts R1: `seq 1 500` reopened shows 1 to 8
//! and `[truncated 492 lines]`). Every other tool keeps the original's rows.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use zc_term::node::{Edges, Node};
use zc_term::wrap::{self, Span, WrapMode, WrapOptions};

use crate::app_model::{
    Message, MessageRole, ToolPartStatus, ToolResultDisplay, ToolResultDisplayLine,
    ToolResultDisplayTone, ToolTranscriptPart, TranscriptPart,
};
use crate::app_shiki_diff_view::{
    ShikiDiffHighlightJob, ShikiDiffView, ShikiDiffViewProps, diff_view_for_width, shiki_diff_node,
};
use crate::app_shiki_highlighter::ShikiHighlightLines;
use crate::app_terminal_width::truncate_display;
use crate::app_thought_components::ThoughtPlace;
use crate::app_workflow_mirror::TuiWorkflowCard;
use crate::theme::active_tui_theme;
use crate::theme::legacy_palette::{background, foreground, palette};

/// The tools whose rows show their whole output on the screen (the user's order, BRIEF-24).
pub const FULL_OUTPUT_TOOLS: [&str; 2] = ["Bash", "TaskOutput"];

const MAX_OUTPUT_LINES: usize = 8;
const OUTPUT_LINE_INDENT_WIDTH: usize = 4;
const TOOL_DETAIL_INDENT: &str = "  ";
const TOOL_OUTPUT_LINE_INDENT: &str = "    ";

/// The palette role of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolRowTone {
    /// `palette.muted`.
    Muted,
    /// `palette.success` (a completed call without a title).
    Success,
    /// `palette.danger` (a failed call, the error row).
    Danger,
    /// `palette.accent` (a running call without a title).
    Accent,
    /// `palette.warning` (a pending call without a title).
    Warning,
    /// A diff row: added.
    DiffAdded,
    /// A diff row: removed.
    DiffRemoved,
    /// A diff row: header or hunk line.
    DiffMeta,
    /// A diff row: context.
    DiffContext,
}

/// The colours of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolRowStyle {
    /// `fg`.
    pub fg: &'static str,
    /// `bg`, of an added and a removed line.
    pub bg: Option<&'static str>,
}

impl ToolRowTone {
    /// The colours in the active theme (`styleForDiffLine` for a line of a diff).
    pub fn style(self) -> ToolRowStyle {
        let (palette, theme) = (palette(), active_tui_theme(None));
        let (fg, bg) = match self {
            ToolRowTone::Muted => (palette.muted, None),
            ToolRowTone::Success => (palette.success, None),
            ToolRowTone::Danger => (palette.danger, None),
            ToolRowTone::Accent => (palette.accent, None),
            ToolRowTone::Warning => (palette.warning, None),
            ToolRowTone::DiffAdded => (theme.diff_added, Some(theme.diff_added_bg)),
            ToolRowTone::DiffRemoved => (theme.diff_removed, Some(theme.diff_removed_bg)),
            ToolRowTone::DiffMeta => (theme.diff_line_number, None),
            ToolRowTone::DiffContext => (theme.diff_context, None),
        };
        ToolRowStyle { fg, bg }
    }
}

/// One drawn row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRow {
    /// The text.
    pub text: String,
    /// The role.
    pub tone: ToolRowTone,
}

/// A part of what `ToolTranscriptPartView` draws, top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolTranscriptNode<'a> {
    /// A row.
    Row(ToolRow),
    /// `ShikiDiffView`: the host keeps one [`ShikiDiffView`] for the call ([`ToolDiffViews`]) and
    /// draws it with these props.
    Diff(ShikiDiffViewProps<'a>),
}

/// `ToolTranscriptPartView`: the title, the detail rows, the result (a structured patch as the
/// diff view, else its display lines), up to eight output rows and the error.
pub fn tool_transcript_part_view(
    part: &ToolTranscriptPart,
    terminal_width: usize,
) -> Vec<ToolTranscriptNode<'_>> {
    let mut nodes: Vec<ToolTranscriptNode<'_>> = rows_before_result(part)
        .into_iter()
        .map(ToolTranscriptNode::Row)
        .collect();
    if let Some(display) = &part.result_display {
        match diff_view_props(display, terminal_width) {
            Some(props) => nodes.push(ToolTranscriptNode::Diff(props)),
            None => nodes.extend(display_line_rows(display).map(ToolTranscriptNode::Row)),
        }
    }
    let output_rows = short_output_rows(part, terminal_width);
    nodes.extend(
        rows_after_result(part, output_rows)
            .into_iter()
            .map(ToolTranscriptNode::Row),
    );
    nodes
}

/// The props of the diff view of a result; `None` for a result without a structured patch.
fn diff_view_props(
    display: &ToolResultDisplay,
    terminal_width: usize,
) -> Option<ShikiDiffViewProps<'_>> {
    let patch = display.structured_patch.as_deref();
    Some(ShikiDiffViewProps {
        file_path: display.file_path.as_deref(),
        structured_patch: patch.filter(|patch| !patch.is_empty())?,
        terminal_width,
        truncated: display.truncated.unwrap_or(false),
        view: Some(diff_view_for_width(terminal_width)),
    })
}

/// The [`ShikiDiffView`] of every call with a structured patch that one `ContentPane` draws, by the
/// place of the call: the keys on the way to its component are those of a thought. Who draws a pane
/// keeps one of these as long as the pane is mounted.
#[derive(Debug, Clone, Default)]
pub struct ToolDiffViews {
    views: HashMap<ThoughtPlace, ShikiDiffView>,
}

impl ToolDiffViews {
    /// The pane draws these messages, and `cards` in the place of the calls that launched their
    /// runs. A place without a patch forgets its view. Gives the patches whose colours are to be
    /// asked for, each with the place that [`ToolDiffViews::settle`] takes the answer for.
    pub fn draw(
        &mut self,
        messages: &[Message],
        cards: Option<&BTreeMap<String, TuiWorkflowCard>>,
    ) -> Vec<(ThoughtPlace, ShikiDiffHighlightJob)> {
        let mut before = std::mem::take(&mut self.views);
        let mut jobs = Vec::new();
        for (index, message) in messages.iter().enumerate() {
            if message.role == MessageRole::Timeline {
                continue;
            }
            for (number, part) in message.parts.iter().flatten().enumerate() {
                let TranscriptPart::Tool(part) = part else {
                    continue;
                };
                if cards.is_some_and(|cards| cards.contains_key(&part.tool_call_id)) {
                    continue;
                }
                // The width has no part in what is coloured.
                let display = part.result_display.as_ref();
                let Some(props) = display.and_then(|display| diff_view_props(display, 0)) else {
                    continue;
                };
                let place = ThoughtPlace {
                    message: index,
                    role: message.role,
                    part: number,
                };
                let mut view = before.remove(&place).unwrap_or_default();
                jobs.extend(view.update(&props).map(|job| (place, job)));
                self.views.insert(place, view);
            }
        }
        jobs
    }

    /// The answer of a job of the view at this place.
    pub fn settle(
        &mut self,
        place: ThoughtPlace,
        job: &ShikiDiffHighlightJob,
        segments_by_row: Option<Arc<ShikiHighlightLines>>,
    ) {
        if let Some(view) = self.views.get_mut(&place) {
            view.settle(job, segments_by_row);
        }
    }

    /// The view of the call at this place.
    pub fn view(&self, place: ThoughtPlace) -> Option<&ShikiDiffView> {
        self.views.get(&place)
    }
}

/// The element tree of a call: its rows under each other, each wrapped by words over the full width,
/// with one free row above. The background of an added and a removed line lies under its text alone.
/// `diff` is the call's view of its patch; without one the patch has no colours of its code.
pub fn tool_transcript_part_node(
    view: &[ToolTranscriptNode<'_>],
    diff: Option<&ShikiDiffView>,
) -> Node {
    let rows = view.iter().map(|node| match node {
        ToolTranscriptNode::Row(row) => row_node(row),
        ToolTranscriptNode::Diff(props) => shiki_diff_node(&match diff {
            Some(diff) => diff.view(props),
            None => ShikiDiffView::default().view(props),
        }),
    });
    let mut margin = Edges::NONE;
    margin.top = 1;
    Node::column(rows.collect()).padding(margin)
}

/// One text in the colours of its role.
fn row_node(row: &ToolRow) -> Node {
    let colours = row.tone.style();
    let mut style = foreground(colours.fg);
    if let Some(bg) = colours.bg {
        style = style.patch(background(bg));
    }
    Node::label(&row.text, style)
}

/// The rows of a tool part at `terminal_width` columns: the title (muted when the part has one,
/// else `Tool <name> <status>` in the status colour), the detail rows, the result display, up to
/// eight output rows under `output:`, and the error.
pub fn tool_transcript_part_rows(part: &ToolTranscriptPart, terminal_width: usize) -> Vec<ToolRow> {
    rows_with_output(part, short_output_rows(part, terminal_width))
}

/// The rows of [`restored_output_lines`] under the output indent.
fn short_output_rows(part: &ToolTranscriptPart, terminal_width: usize) -> Vec<String> {
    part.output
        .as_deref()
        .map(|output| restored_output_lines(output, terminal_width))
        .unwrap_or_default()
        .into_iter()
        .map(|line| format!("{TOOL_OUTPUT_LINE_INDENT}{line}"))
        .collect()
}

/// Whether the screen shows every line of `tool_name`'s output ([`FULL_OUTPUT_TOOLS`]).
pub fn shows_full_output(tool_name: &str) -> bool {
    FULL_OUTPUT_TOOLS.contains(&tool_name)
}

/// The rows the screen draws for a tool part: [`tool_transcript_part_rows`], except that a tool
/// of [`shows_full_output`] shows its whole output ([`full_output_rows`]; the user's order,
/// see the module text). Every row fits `terminal_width` columns except the title, detail,
/// result and error rows, which the screen wraps as before.
pub fn screen_tool_part_rows(part: &ToolTranscriptPart, terminal_width: usize) -> Vec<ToolRow> {
    if !shows_full_output(&part.tool_name) {
        return tool_transcript_part_rows(part, terminal_width);
    }
    let output_rows = part
        .output
        .as_deref()
        .map(|output| full_output_rows(output, terminal_width))
        .unwrap_or_default();
    rows_with_output(part, output_rows)
}

/// Every line of `output`, each under the output indent and wrapped by cluster at
/// `terminal_width` columns (the indent repeated on each continuation row; nothing trimmed or
/// cut; tabs expanded to stops of four columns from the row's start, control characters dropped
/// as the grid requires). A final newline ends the last line and opens no row; an output of
/// blank lines only has no rows, as the original's component draws none for it.
pub fn full_output_rows(output: &str, terminal_width: usize) -> Vec<String> {
    let width = terminal_width
        .saturating_sub(OUTPUT_LINE_INDENT_WIDTH)
        .max(1);
    let mut lines: Vec<&str> = output
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    if lines.iter().all(|line| line.trim().is_empty()) {
        return Vec::new();
    }
    let options = WrapOptions {
        mode: WrapMode::Char,
        tab_width: OUTPUT_LINE_INDENT_WIDTH,
        trim_wrapped: false,
    };
    let mut rows = Vec::with_capacity(lines.len());
    for line in lines {
        for piece in wrap::wrap_with(&[Span::plain(line)], width, &options) {
            rows.push(format!("{TOOL_OUTPUT_LINE_INDENT}{}", piece.text()));
        }
    }
    rows
}

/// The rows of `part` with `output_rows` (whole row texts, indent included) under `output:`; a
/// structured patch as its display lines.
fn rows_with_output(part: &ToolTranscriptPart, output_rows: Vec<String>) -> Vec<ToolRow> {
    let mut rows = rows_before_result(part);
    if let Some(display) = &part.result_display {
        rows.extend(display_line_rows(display));
    }
    rows.extend(rows_after_result(part, output_rows));
    rows
}

/// The title, the detail rows and the title of the result. An empty title keeps the status
/// colour; an empty title of the result has no row.
fn rows_before_result(part: &ToolTranscriptPart) -> Vec<ToolRow> {
    let mut rows = Vec::new();
    let title = part
        .title
        .clone()
        .unwrap_or_else(|| format!("Tool {} {}", part.tool_name, part.status.as_str()));
    rows.push(ToolRow {
        text: title,
        tone: if part.title.as_deref().is_some_and(|title| !title.is_empty()) {
            ToolRowTone::Muted
        } else {
            color_for_status(part.status)
        },
    });
    let result_title = part
        .result_display
        .as_ref()
        .and_then(|display| display.title.as_ref())
        .filter(|title| !title.is_empty());
    for line in part.detail_lines.iter().chain(result_title) {
        rows.push(ToolRow {
            text: format!("{TOOL_DETAIL_INDENT}{line}"),
            tone: ToolRowTone::Muted,
        });
    }
    rows
}

/// The display lines of a result.
fn display_line_rows(display: &ToolResultDisplay) -> impl Iterator<Item = ToolRow> + '_ {
    display.lines.iter().map(|line| ToolRow {
        text: format!("{TOOL_DETAIL_INDENT}{}", line.text),
        tone: tone_for_diff_line(line),
    })
}

/// The output under its title, and the error unless it is empty.
fn rows_after_result(part: &ToolTranscriptPart, output_rows: Vec<String>) -> Vec<ToolRow> {
    let mut rows = Vec::new();
    if !output_rows.is_empty() {
        rows.push(ToolRow {
            text: format!("{TOOL_DETAIL_INDENT}output:"),
            tone: ToolRowTone::Muted,
        });
        for text in output_rows {
            rows.push(ToolRow {
                text,
                tone: ToolRowTone::Muted,
            });
        }
    }
    if let Some(error) = part.error.as_ref().filter(|error| !error.is_empty()) {
        rows.push(ToolRow {
            text: error.clone(),
            tone: ToolRowTone::Danger,
        });
    }
    rows
}

/// The colour of a status.
pub fn color_for_status(status: ToolPartStatus) -> ToolRowTone {
    match status {
        ToolPartStatus::Completed => ToolRowTone::Success,
        ToolPartStatus::Failed => ToolRowTone::Danger,
        ToolPartStatus::Running => ToolRowTone::Accent,
        ToolPartStatus::Pending => ToolRowTone::Warning,
    }
}

fn tone_for_diff_line(line: &ToolResultDisplayLine) -> ToolRowTone {
    match line.tone {
        ToolResultDisplayTone::Addition => ToolRowTone::DiffAdded,
        ToolResultDisplayTone::Deletion => ToolRowTone::DiffRemoved,
        ToolResultDisplayTone::Meta => ToolRowTone::DiffMeta,
        ToolResultDisplayTone::Context => ToolRowTone::DiffContext,
    }
}

/// The first eight output lines cut to the width, a `[truncated N lines]` row when there are
/// more, blank rows dropped.
pub fn restored_output_lines(output: &str, terminal_width: usize) -> Vec<String> {
    let width = terminal_width
        .saturating_sub(OUTPUT_LINE_INDENT_WIDTH)
        .max(20);
    let lines: Vec<&str> = output
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let mut visible: Vec<String> = lines
        .iter()
        .take(MAX_OUTPUT_LINES)
        .map(|line| truncate_display(line, width))
        .collect();
    if lines.len() > MAX_OUTPUT_LINES {
        visible.push(format!(
            "[truncated {} lines]",
            lines.len() - MAX_OUTPUT_LINES
        ));
    }
    visible
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_rt::CancelToken;

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_locale::default_tui_copy;
    use crate::app_shiki_highlighter::ShikiHighlighting;
    use crate::app_shiki_highlighter::tests::ScriptedLibrary;
    use crate::app_startup::tests::{ComparedScreens, screen_rows, unequal_rows};
    use crate::app_subagent_view::tests::{transcript_host_node, transcript_messages};
    use crate::app_thought_components::ThoughtTranscriptPartViews;
    use crate::app_view::transcript_part_node;
    use crate::app_workflow_card::DEFAULT_TERMINAL_WIDTH;
    use crate::app_workflow_card::tests::recorded_card;
    use crate::theme::legacy_palette::terminal_color;

    /// A part of the view as the records write it: the diff view by its name and props.
    fn node_tree(node: &ToolTranscriptNode<'_>) -> Value {
        match node {
            ToolTranscriptNode::Row(row) => {
                let colours = row.tone.style();
                let mut style = json!({"fg": colours.fg});
                if let Some(bg) = colours.bg {
                    style["bg"] = json!(bg);
                }
                json!(["text", {"style": style}, [row.text]])
            }
            ToolTranscriptNode::Diff(diff) => {
                let mut props = json!({
                    "structuredPatch": diff.structured_patch,
                    "terminalWidth": diff.terminal_width,
                    "view": diff.view.unwrap().as_str()
                });
                if let Some(path) = diff.file_path {
                    props["filePath"] = json!(path);
                }
                if diff.truncated {
                    props["truncated"] = json!(true);
                }
                json!(["ShikiDiffView", props, []])
            }
        }
    }

    #[test]
    fn a_call_is_drawn_as_recorded() {
        let records = components_record("toolPartView");
        assert_eq!(records.len(), 52);
        for record in records {
            let part: ToolTranscriptPart = serde_json::from_value(record["part"].clone()).unwrap();
            let width = record["terminalWidth"]
                .as_u64()
                .map_or(DEFAULT_TERMINAL_WIDTH, |width| width as usize);
            let view = tool_transcript_part_view(&part, width);
            let children: Vec<Value> = view.iter().map(node_tree).collect();
            let style = json!({
                "backgroundColor": "transparent",
                "flexDirection": "column",
                "marginTop": 1,
                "width": "100%"
            });
            let tree = json!([["box", {"style": style}, children]]);
            assert_eq!(tree, record["tree"], "{width} {}", record["part"]);
            // The screen's rows are the same but for the patch.
            let rows: Vec<ToolTranscriptNode<'_>> = tool_transcript_part_rows(&part, width)
                .into_iter()
                .map(ToolTranscriptNode::Row)
                .collect();
            let has_diff = view
                .iter()
                .any(|node| matches!(node, ToolTranscriptNode::Diff(_)));
            assert_eq!(rows == view, !has_diff);
        }
    }

    /// Every row and colour of lanes/t18/tool_frames_probe.out: `ContentPane` alone and
    /// `SubagentView` with calls that hold no diff view, and the recorded element trees alone. The
    /// rows of the pinned count differ in the thumb of the scroll bar alone, and only by what the box
    /// showed before. The content of two screens fits without the bar and not beside it: the
    /// original leaves the bar as it was, so there the rows of a screen that was higher before are
    /// compared, and the others are counted.
    #[test]
    fn calls_without_a_diff_are_drawn_as_recorded() {
        let (thoughts, diffs) = (
            ThoughtTranscriptPartViews::default(),
            ToolDiffViews::default(),
        );
        let trees = components_record("toolPartView");
        let (mut hosts, mut alone) = (ComparedScreens::default(), ComparedScreens::default());
        let (mut cases, mut beside_the_bar) = (0, 0);
        for line in include_str!("../../../lanes/t18/tool_frames_probe.out").lines() {
            let (host, case) = line.split_once('\t').unwrap();
            let case: Value = serde_json::from_str(case).unwrap();
            let size = |name: &str| u16::try_from(case[name].as_u64().unwrap()).unwrap();
            let size = (size("width"), size("height"));
            let stage = &case["stages"][0];
            if host != "tree" {
                let messages = transcript_messages(host, &case);
                let node = transcript_host_node(host, &case, &messages, &mut |part| {
                    transcript_part_node(part, default_tui_copy(), &thoughts, &diffs)
                });
                let at = format!("{host} {} {size:?}", case["key"]);
                if case["shrunk"].is_array() {
                    let found = screen_rows(&node, size.0, size.1);
                    beside_the_bar += unequal_rows(&found, &stage["rows"]).len();
                    hosts.compare(&at, &node, size, &json!({"rows": case["shrunk"]}));
                } else {
                    hosts.compare(&at, &node, size, stage);
                }
                continue;
            }
            for at in case["at"].as_array().unwrap() {
                let part = trees[at.as_u64().unwrap() as usize]["part"].clone();
                let part: ToolTranscriptPart = serde_json::from_value(part).unwrap();
                let view = tool_transcript_part_view(&part, usize::from(size.0));
                let node = Node::column(vec![tool_transcript_part_node(&view, None)]);
                alone.compare(&format!("tree {at}"), &node, size, stage);
                cases += 1;
            }
        }
        let (count, first) = hosts.unequal();
        assert_eq!((hosts.counts, count), ((252, 36, 3606), 0), "{first}");
        assert_eq!((hosts.thumbs, hosts.bars, beside_the_bar), (92, 0, 107));
        let (count, first) = alone.unequal();
        assert_eq!(
            (alone.counts, count, cases),
            ((44, 44, 2650), 0, 44),
            "{first}"
        );
        assert_eq!((alone.thumbs, alone.bars), (0, 0));
    }

    /// Asks the scripted library for the colours of every job and hands the answers to the views.
    fn answer(
        diffs: &mut ToolDiffViews,
        jobs: Vec<(ThoughtPlace, ShikiDiffHighlightJob)>,
        highlighting: &Arc<ShikiHighlighting>,
    ) {
        for (place, job) in jobs {
            let colours = job.run(highlighting, &CancelToken::new());
            diffs.settle(place, &job, colours);
        }
    }

    /// Every row and colour of lanes/t18/diff_frames_probe.out, before and after the colour library
    /// answers: `ContentPane` alone and `SubagentView` with calls that hold a patch, the recorded
    /// element trees alone, and panes whose messages change, with the number of patches the library
    /// was asked for. The rows of the pinned count differ in the thumb of the scroll bar alone, and
    /// only by what the box showed before.
    #[test]
    fn calls_with_a_diff_are_drawn_as_recorded() {
        let thoughts = ThoughtTranscriptPartViews::default();
        let trees = components_record("toolPartView");
        let (mut hosts, mut alone) = (ComparedScreens::default(), ComparedScreens::default());
        let (mut scripts, mut cases) = (ComparedScreens::default(), 0);
        for line in include_str!("../../../lanes/t18/diff_frames_probe.out").lines() {
            let (host, case) = line.split_once('\t').unwrap();
            let case: Value = serde_json::from_str(case).unwrap();
            let size = |name: &str| u16::try_from(case[name].as_u64().unwrap()).unwrap();
            let size = (size("width"), size("height"));
            let stages = case["stages"].as_array().unwrap();
            let library = ScriptedLibrary::default();
            let highlighting = Arc::new(ShikiHighlighting::new(Arc::new(library.clone())));
            let mut diffs = ToolDiffViews::default();
            if host == "tree" {
                for at in case["at"].as_array().unwrap() {
                    let part = &trees[at.as_u64().unwrap() as usize]["part"];
                    let part: ToolTranscriptPart = serde_json::from_value(part.clone()).unwrap();
                    let view = tool_transcript_part_view(&part, usize::from(size.0));
                    let mut diff = ShikiDiffView::default();
                    let props = view.iter().find_map(|node| match node {
                        ToolTranscriptNode::Diff(props) => Some(props),
                        ToolTranscriptNode::Row(_) => None,
                    });
                    let mut job = diff.update(props.unwrap());
                    for stage in stages {
                        if stage["name"] == "answered" {
                            let job = job.take().unwrap();
                            let colours = job.run(&highlighting, &CancelToken::new());
                            diff.settle(&job, colours);
                        }
                        let node = tool_transcript_part_node(&view, Some(&diff));
                        let at = format!("tree {at} {}", stage["name"]);
                        alone.compare(&at, &Node::column(vec![node]), size, stage);
                    }
                    cases += 1;
                }
                continue;
            }
            let script = host == "script";
            let mut messages = match script {
                true => serde_json::from_value(case["messages"][0].clone()).unwrap(),
                false => transcript_messages(host, &case),
            };
            let mut jobs = diffs.draw(&messages, None);
            for (number, stage) in stages.iter().enumerate() {
                if number >= 2 {
                    let changed = case["messages"][number - 1].clone();
                    messages = serde_json::from_value(changed).unwrap();
                    jobs = diffs.draw(&messages, None);
                }
                if number >= 1 {
                    answer(&mut diffs, std::mem::take(&mut jobs), &highlighting);
                }
                if script && number >= 1 {
                    let asked = library.calls().into_iter();
                    let asked = asked.filter(|call| call[0] == "tokens").count();
                    assert_eq!(json!(asked), case["asked"][number - 1], "{}", case["key"]);
                }
                let pane = if script { "pane" } else { host };
                let node = transcript_host_node(pane, &case, &messages, &mut |part| {
                    transcript_part_node(part, default_tui_copy(), &thoughts, &diffs)
                });
                let at = format!("{host} {} {size:?} {}", case["key"], stage["name"]);
                let compared = if script { &mut scripts } else { &mut hosts };
                compared.compare(&at, &node, size, stage);
            }
        }
        let (count, first) = hosts.unequal();
        assert_eq!((hosts.counts, count), ((160, 160, 34640), 0), "{first}");
        assert_eq!((hosts.thumbs, hosts.bars, hosts.thumb_cells), (76, 0, 46));
        let (count, first) = alone.unequal();
        let counts = (alone.counts, scripts.counts);
        assert_eq!((count, cases), (0, 8), "{first}");
        assert_eq!((alone.thumbs, alone.bars), (0, 0));
        let (count, first) = scripts.unequal();
        assert_eq!(count, 0, "{first}");
        assert_eq!((scripts.thumbs, scripts.bars), (0, 0));
        assert_eq!(counts, ((16, 16, 1810), (22, 22, 1932)));
    }

    /// The answer for a call that is gone does not colour the patch of the call that came in its
    /// place, and a call whose run has a card has no view of its patch.
    #[test]
    fn a_patch_takes_no_answer_of_its_predecessor() {
        let messages = |line: &str| -> Vec<Message> {
            serde_json::from_value(json!([{"role": "agent", "content": "", "parts": [{
                "type": "tool", "toolCallId": "c1", "toolName": "Edit", "status": "completed",
                "detailLines": [],
                "resultDisplay": {"filePath": "a.rs", "lines": [], "structuredPatch": [
                    {"oldStart": 1, "oldLines": 0, "newStart": 1, "newLines": 1, "lines": [line]}
                ]}
            }]}]))
            .unwrap()
        };
        let highlighting = Arc::new(ShikiHighlighting::new(Arc::new(ScriptedLibrary::default())));
        let mut diffs = ToolDiffViews::default();
        let late = diffs.draw(&messages("+gone"), None);
        assert!(diffs.draw(&[], None).is_empty());
        let next = diffs.draw(&messages("+here"), None);
        let place = next[0].0;
        assert_eq!((late.len(), next.len(), late[0].0), (1, 1, place));
        let new_patch = messages("+here");
        let Some([TranscriptPart::Tool(part)]) = new_patch[0].parts.as_deref() else {
            panic!("one call");
        };
        let view = tool_transcript_part_view(part, 80);
        let coloured = |diffs: &ToolDiffViews| {
            let node = tool_transcript_part_node(&view, diffs.view(place));
            format!("{node:?}").contains(&format!("{:?}", terminal_color("#112233")))
        };
        answer(&mut diffs, late, &highlighting);
        assert!(!coloured(&diffs));
        answer(&mut diffs, next, &highlighting);
        assert!(coloured(&diffs));
        let card = recorded_card(&components_record("workflowCard")[0]["card"]);
        let cards = BTreeMap::from([("c1".to_string(), card)]);
        assert!(diffs.draw(&new_patch, Some(&cards)).is_empty());
        assert!(diffs.view(place).is_none());
    }

    fn part(title: Option<&str>, status: ToolPartStatus) -> ToolTranscriptPart {
        ToolTranscriptPart {
            detail_lines: vec!["offset: 3".to_string()],
            error: None,
            output: None,
            result_display: None,
            status,
            title: title.map(str::to_string),
            tool_call_id: "c".to_string(),
            tool_name: "Read".to_string(),
        }
    }

    #[test]
    fn a_titled_row_is_muted_and_an_untitled_one_shows_its_status() {
        let rows = tool_transcript_part_rows(&part(Some("Read a.rs"), ToolPartStatus::Running), 80);
        assert_eq!(
            rows[0],
            ToolRow {
                text: "Read a.rs".to_string(),
                tone: ToolRowTone::Muted
            }
        );
        assert_eq!(rows[1].text, "  offset: 3");
        let mut failed = part(None, ToolPartStatus::Failed);
        failed.error = Some("File does not exist.".to_string());
        let rows = tool_transcript_part_rows(&failed, 80);
        assert_eq!(rows[0].text, "Tool Read failed");
        assert_eq!(rows[0].tone, ToolRowTone::Danger);
        assert_eq!(rows.last().unwrap().text, "File does not exist.");
    }

    #[test]
    fn output_shows_eight_lines_and_a_truncation_row() {
        let output: Vec<String> = (1..=10).map(|n| format!("line {n}")).collect();
        let lines = restored_output_lines(&output.join("\n"), 80);
        assert_eq!(lines.len(), 9);
        assert_eq!(lines[8], "[truncated 2 lines]");
        assert_eq!(restored_output_lines("a\n\n  \nb", 80), ["a", "b"]);
    }

    fn bash(output: &str) -> ToolTranscriptPart {
        ToolTranscriptPart {
            detail_lines: vec!["command: seq 1 500".to_string()],
            error: None,
            output: Some(output.to_string()),
            result_display: None,
            status: ToolPartStatus::Completed,
            title: None,
            tool_call_id: "c".to_string(),
            tool_name: "Bash".to_string(),
        }
    }

    /// The user's order (BRIEF-24), not the original: every line of a Bash output, where the
    /// original's component shows eight and `[truncated 492 lines]`.
    #[test]
    fn a_bash_row_on_the_screen_shows_every_line_of_its_output() {
        let lines: Vec<String> = (1..=500).map(|n| n.to_string()).collect();
        let part = bash(&lines.join("\n"));
        let original = tool_transcript_part_rows(&part, 100);
        assert_eq!(original.len(), 2 + 1 + 9);
        assert_eq!(original.last().unwrap().text, "    [truncated 492 lines]");
        let rows = screen_tool_part_rows(&part, 100);
        let texts: Vec<&str> = rows.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts.len(), 2 + 1 + 500);
        assert_eq!(
            texts[..4],
            [
                "Tool Bash completed",
                "  command: seq 1 500",
                "  output:",
                "    1"
            ]
        );
        assert_eq!(texts[502], "    500");
        assert!(
            rows.iter()
                .skip(2)
                .all(|row| row.tone == ToolRowTone::Muted)
        );
        // TaskOutput is drawn the same way; Read keeps the original's rows.
        let mut task = part.clone();
        task.tool_name = "TaskOutput".to_string();
        assert_eq!(screen_tool_part_rows(&task, 100).len(), 503);
        let mut read = part;
        read.tool_name = "Read".to_string();
        assert_eq!(
            screen_tool_part_rows(&read, 100),
            tool_transcript_part_rows(&read, 100)
        );
    }

    #[test]
    fn full_output_rows_wrap_long_lines_and_keep_every_character() {
        let long: String = (1..=60).map(|n| format!("w{n:03} ")).collect();
        let long = long.trim_end().to_string();
        assert_eq!(long.len(), 299);
        let rows = full_output_rows(&long, 100);
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|row| row.starts_with("    ")));
        assert_eq!(rows[0].len(), 100);
        let joined: String = rows.iter().map(|row| &row[4..]).collect();
        assert_eq!(joined, long);
        // Blank lines inside stay, a final newline opens no row, CR LF ends a line.
        assert_eq!(full_output_rows("a\n\nb\n", 80), ["    a", "    ", "    b"]);
        assert_eq!(full_output_rows("a\r\nb", 80), ["    a", "    b"]);
        assert!(full_output_rows("", 80).is_empty());
        assert!(full_output_rows("\n  \n", 80).is_empty());
        // Tabs expand to stops of four from the row's start; a narrow screen still has a column.
        assert_eq!(full_output_rows("a\tb", 80), ["    a   b"]);
        assert_eq!(full_output_rows("abc", 3), ["    a", "    b", "    c"]);
    }
}
