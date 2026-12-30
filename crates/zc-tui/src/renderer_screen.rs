//! The first piece of the renderer, a file of the port's own: a screen of the interface to an
//! element tree, and that tree to the cells of a terminal, all in memory. The original has no such
//! file; there React and its terminal library do this.
//!
//! Two halves, both for the thread that has the screen. [`TuiScreenParts::node`] makes a tree that
//! owns all it shows. [`paint_screen`] lays such a tree out and paints it, and needs nothing else;
//! it must stay in that thread, because the painters of `zc_term` write into their widgets.
//!
//! What a mounted component keeps between two screens (React's state) is in [`TuiScreenParts`]:
//! where a transcript is scrolled to, which thoughts are unfolded, the colours of the patches, the
//! frames of the two animations. A part that is no longer shown loses its state, as an unmounted
//! component does; the main transcript stays mounted under a subagent's view. Read from the views'
//! own words, not probed: that the sidebar's list loses its state with the sidebar.
//!
//! There is no thread, no clock and no terminal here. The time is handed in. The colouring of a
//! patch is work for somebody else: the jobs are given out and their answers taken back.
//!
//! What stands on a screen is a user's content: no type here has a debug text, and no error, log
//! line or panic names any of it.
//!
//! `renderer.rs` alone calls this file, and nothing in the program calls that one until the maker
//! of the renderer is written.

use std::sync::Arc;

use zc_term::grid::Grid;
use zc_term::layout::{LayoutTree, layout_with};
use zc_term::node::{Node, Rect};
use zc_term::paint::paint;
use zc_term::widgets::scroll::ScrollState;

use crate::app_components::VIEW_LAYOUT;
use crate::app_empty_transcript::empty_transcript_logo;
use crate::app_input_pane::InputPaneProps;
use crate::app_model::Message;
use crate::app_motion::AnimationFrame;
use crate::app_shiki_diff_view::ShikiDiffHighlightJob;
use crate::app_shiki_highlighter::ShikiHighlightLines;
use crate::app_startup::tui_startup_screen_node;
use crate::app_subagent_view::SubagentViewBody;
use crate::app_thought_components::{ThoughtPlace, ThoughtTranscriptPartViews};
use crate::app_tool_components::ToolDiffViews;
use crate::app_view::{
    AppInputArea, AppSubagentView, AppView, AppViewState, ComposerPart, app_view, app_view_node,
};
use crate::renderer_editor::TuiInputEditor;
use crate::renderer_mouse::{
    CONTENT_PANE_ID, DIRECTORY_ID, TuiMouseAct, TuiMouseMap, TuiMouseTarget,
};
use crate::theme::legacy_palette;
use crate::tui::TuiScreen;

/// What one mounted transcript keeps.
struct TranscriptParts {
    scroll: ScrollState,
    thoughts: ThoughtTranscriptPartViews,
    diffs: ToolDiffViews,
}

impl Default for TranscriptParts {
    fn default() -> TranscriptParts {
        TranscriptParts {
            scroll: ScrollState::following(),
            thoughts: ThoughtTranscriptPartViews::default(),
            diffs: ToolDiffViews::default(),
        }
    }
}

/// What the sidebar's list of subagents keeps.
#[derive(Default)]
struct DirectoryParts {
    scroll: ScrollState,
    ended_open: bool,
}

/// What the parts of a screen keep from one screen to the next. One for each terminal.
#[derive(Default)]
pub struct TuiScreenParts {
    transcript: TranscriptParts,
    /// The transcript of the child session that is shown, with the session's id.
    subagent: Option<(String, TranscriptParts)>,
    directory: DirectoryParts,
    /// The shimmer of the logo, while the main transcript is empty.
    logo: Option<AnimationFrame>,
    /// The spinner of the input's status, while that part is there.
    spinner: Option<AnimationFrame>,
    /// The editor of the input box; it is there while the input area is the composer.
    editor: TuiInputEditor,
    /// Whether the editor is there, where that changed and nobody has asked yet.
    editor_change: Option<bool>,
    /// Where the last screen's scrolling areas show.
    mouse: TuiMouseMap,
}

/// A patch whose colours are to be asked for. The answer goes to [`TuiScreenParts::settle_diff`].
pub struct TuiDiffJob {
    /// The child session in whose transcript the patch is; `None` in the main one.
    child_session: Option<String>,
    place: ThoughtPlace,
    /// The work (it may take long).
    pub job: ShikiDiffHighlightJob,
}

/// A screen as a tree that owns all it shows.
pub struct TuiScreenNode {
    /// The tree, for [`paint_screen`].
    pub node: Node,
    /// The patches that are new or have changed since the last screen.
    pub diff_jobs: Vec<TuiDiffJob>,
    /// Something visible moves by itself: the same screen gives another tree a little later.
    pub animated: bool,
}

impl TuiScreenParts {
    /// Takes in what the layout of the last screen says: where its scrolling areas show, and how
    /// long they are. Without that length no wheel moves them.
    pub(crate) fn laid_out(&mut self, tree: &LayoutTree) {
        let pane = if self.subagent.is_some() {
            TuiMouseTarget::SubagentTranscript
        } else {
            TuiMouseTarget::Transcript
        };
        let areas = [
            (CONTENT_PANE_ID, pane),
            (DIRECTORY_ID, TuiMouseTarget::Directory),
        ];
        for (id, target) in areas {
            let metrics = tree.scroll_metrics(id);
            if let (Some(metrics), Some(scroll)) = (metrics, self.scroll_of(target)) {
                scroll.apply_metrics(metrics);
            }
        }
        self.mouse = TuiMouseMap::of(tree, &areas);
    }

    /// Does what `event` asks for; whether another part of an area shows now.
    pub(crate) fn on_mouse(&mut self, event: zc_term::event::MouseEvent) -> bool {
        let Some(TuiMouseAct::Wheel(target, event)) = TuiMouseAct::of(event, &self.mouse) else {
            return false;
        };
        let Some(scroll) = self.scroll_of(target) else {
            return false;
        };
        let before = scroll.offset();
        // Its answer is `true` for every wheel, also where nothing moved.
        scroll.handle_mouse(&event);
        scroll.offset() != before
    }

    fn scroll_of(&mut self, target: TuiMouseTarget) -> Option<&mut ScrollState> {
        match target {
            TuiMouseTarget::Transcript => Some(&mut self.transcript.scroll),
            TuiMouseTarget::SubagentTranscript => {
                self.subagent.as_mut().map(|(_, parts)| &mut parts.scroll)
            }
            TuiMouseTarget::Directory => Some(&mut self.directory.scroll),
        }
    }

    /// The tree of `screen` on a terminal with this many rows, at `now_ms`.
    pub fn node(&mut self, screen: &TuiScreen<'_>, rows: u16, now_ms: f64) -> TuiScreenNode {
        match screen {
            TuiScreen::Startup(view) => {
                self.update_editor(None);
                TuiScreenNode {
                    node: tui_startup_screen_node(view),
                    diff_jobs: Vec::new(),
                    animated: false,
                }
            }
            TuiScreen::App(props) => {
                let view = app_view(props);
                self.update_editor(input_box(&view.input_area));
                self.app_node(&view, rows, now_ms)
            }
        }
    }

    /// The editor of the input box, the same one for every screen.
    pub(crate) fn editor(&self) -> &TuiInputEditor {
        &self.editor
    }

    /// Whether the editor is there, where the last screens changed that; asked once.
    pub(crate) fn take_editor_change(&mut self) -> Option<bool> {
        self.editor_change.take()
    }

    fn update_editor(&mut self, shown: Option<(&InputPaneProps<'_>, i64)>) {
        let change = self.editor.update(shown);
        self.editor_change = change.or(self.editor_change);
    }

    /// The colours of `job`'s patch; `None` where there are none. They are dropped where the patch
    /// is no longer shown.
    pub fn settle_diff(&mut self, job: &TuiDiffJob, colours: Option<Arc<ShikiHighlightLines>>) {
        let parts = match (&job.child_session, &mut self.subagent) {
            (None, _) => &mut self.transcript,
            (Some(asked), Some((shown, parts))) if asked == shown => parts,
            (Some(_), _) => return,
        };
        parts.diffs.settle(job.place, &job.job, colours);
    }

    fn app_node(&mut self, view: &AppView<'_>, rows: u16, now_ms: f64) -> TuiScreenNode {
        let mut diff_jobs = Vec::new();
        self.transcript.thoughts.draw(&view.transcript.messages);
        let cards = view.transcript.workflow_cards_by_tool_call_id;
        let jobs = self.transcript.diffs.draw(&view.transcript.messages, cards);
        diff_jobs.extend(jobs.into_iter().map(|(place, job)| TuiDiffJob {
            child_session: None,
            place,
            job,
        }));

        let subagent = view.subagent_view.as_ref().and_then(AppSubagentView::view);
        match subagent.map(|subagent| subagent.body) {
            Some(SubagentViewBody::Transcript { key, messages, .. }) => {
                diff_jobs.extend(self.draw_subagent(key, &messages));
            }
            Some(SubagentViewBody::Rows(_)) | None => self.subagent = None,
        }
        if view.sidebar.is_none() {
            self.directory = DirectoryParts::default();
        }

        let logo_moves = view.transcript.animate_empty_logo;
        let logo = if view.transcript.messages.is_empty() {
            let frame = self
                .logo
                .get_or_insert_with(|| AnimationFrame::shimmer(now_ms));
            frame.advance(logo_moves, now_ms);
            empty_transcript_logo(logo_moves.then_some(&*frame))
        } else {
            self.logo = None;
            empty_transcript_logo(None)
        };
        let status = active_status(&view.input_area);
        if let Some(active) = status {
            self.spinner
                .get_or_insert_with(|| AnimationFrame::spinner(now_ms))
                .advance(active, now_ms);
        } else {
            self.spinner = None;
        }

        let unmounted = TranscriptParts::default();
        let subagent = self
            .subagent
            .as_ref()
            .map_or(&unmounted, |(_, parts)| parts);
        let state = AppViewState {
            transcript_scroll: &self.transcript.scroll,
            transcript_thoughts: &self.transcript.thoughts,
            subagent_scroll: &subagent.scroll,
            subagent_thoughts: &subagent.thoughts,
            transcript_diffs: &self.transcript.diffs,
            subagent_diffs: &subagent.diffs,
            directory_scroll: &self.directory.scroll,
            ended_subagents_open: self.directory.ended_open,
            terminal_height: usize::from(rows),
            logo: &logo,
            spinner_ms: self.spinner.map_or(0.0, |frame| frame.frame_ms()),
            editor: &self.editor,
        };
        TuiScreenNode {
            node: app_view_node(view, &state),
            diff_jobs,
            animated: view.conversation_visible
                && (status == Some(true) || (logo_moves && self.logo.is_some())),
        }
    }

    /// The transcript of the child session `key` is shown: another session than before begins with
    /// nothing kept.
    fn draw_subagent(&mut self, key: String, messages: &[Message]) -> Vec<TuiDiffJob> {
        let kept = self.subagent.take().filter(|(shown, _)| *shown == key);
        let (_, parts) = self
            .subagent
            .insert(kept.unwrap_or_else(|| (key.clone(), TranscriptParts::default())));
        parts.thoughts.draw(messages);
        let jobs = parts.diffs.draw(messages, None);
        jobs.into_iter()
            .map(|(place, job)| TuiDiffJob {
                child_session: Some(key.clone()),
                place,
                job,
            })
            .collect()
    }
}

/// The props of the input box and its `resetCursorToEndVersion`; `None` where it is not there.
fn input_box<'b, 'a>(area: &'b AppInputArea<'a>) -> Option<(&'b InputPaneProps<'a>, i64)> {
    let AppInputArea::Composer(parts) = area else {
        return None;
    };
    parts.iter().find_map(|part| match part {
        ComposerPart::Input {
            props,
            reset_cursor_to_end_version,
        } => Some((props, *reset_cursor_to_end_version)),
        _ => None,
    })
}

/// Whether the input's status shows a running turn; `None` where that part is not there.
fn active_status(area: &AppInputArea<'_>) -> Option<bool> {
    let AppInputArea::Composer(parts) = area else {
        return None;
    };
    parts.iter().find_map(|part| match part {
        ComposerPart::ActiveStatus { active, .. } => Some(*active),
        _ => None,
    })
}

/// A painted screen.
pub struct TuiPaintedScreen {
    /// Where each element is.
    pub tree: LayoutTree,
    /// The cells.
    pub grid: Grid,
}

/// Paints `node` over a whole terminal of `size`, columns and rows. `background` is the colour
/// under everything, a `#rrggbb` text; any other text is the terminal's own.
pub fn paint_screen(node: Node, size: (u16, u16), background: &str) -> TuiPaintedScreen {
    let (cols, rows) = size;
    let root = Node::column(vec![node.flex(1)]).fill(legacy_palette::background(background));
    let tree = layout_with(&root, Rect::from_size(cols, rows), VIEW_LAYOUT);
    let mut grid = Grid::new(cols, rows);
    paint(&tree, &mut grid);
    TuiPaintedScreen { tree, grid }
}

impl TuiDiffJob {
    /// Whether both are for the patch at one place of one transcript, whatever stands in it: of
    /// two such jobs only the newer one's answer is still taken.
    pub(crate) fn is_for_the_patch_of(&self, other: &TuiDiffJob) -> bool {
        self.place == other.place && self.child_session == other.child_session
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::borrow::Cow;

    use serde_json::{Value, json};
    use zc_rt::CancelToken;

    use super::*;
    use crate::app::{TuiApp, TuiAppHost};
    use crate::app_copy::SelectionCopyResult;
    use crate::app_model::MessageRole;
    use crate::app_shiki_highlighter::ShikiHighlighting;
    use crate::app_shiki_highlighter::tests::ScriptedLibrary;
    use crate::app_sidebar_layout::SidebarController;
    use crate::app_startup::tui_startup_screen;
    use crate::app_subagent_view::tests::recorded_controller;
    use crate::app_subagents::Subagents;
    use crate::theme::legacy_palette::terminal_color;
    use crate::types::tests::tui_options;

    /// The screen of an application whose transcript has a message with a patch for each of these
    /// lines of code.
    pub(crate) fn node_of_patches(
        parts: &mut TuiScreenParts,
        lines: &[&str],
        rows: u16,
        now_ms: f64,
    ) -> TuiScreenNode {
        let messages = lines.iter().enumerate().map(|(number, line)| {
            let mut message = patch(line)[0].take();
            message["parts"][0]["toolCallId"] = json!(format!("c{number}"));
            message
        });
        let messages = Value::Array(messages.collect());
        app().view(|props| {
            let view = with_messages(&app_view(props), messages);
            parts.app_node(&view, rows, now_ms)
        })
    }

    #[test]
    fn two_jobs_are_compared_by_their_patch_alone() {
        let mut parts = TuiScreenParts::default();
        let first = node_of_patches(&mut parts, &["one", "two"], SIZE.1, 0.0).diff_jobs;
        let second = node_of_patches(&mut parts, &["one", "other"], SIZE.1, 0.0).diff_jobs;
        let ([one, two], [newer]) = (first.as_slice(), second.as_slice()) else {
            panic!("a job for each new patch, and one for the changed patch alone");
        };
        assert!(newer.is_for_the_patch_of(two), "another text, one patch");
        assert!(!newer.is_for_the_patch_of(one), "another place");
        let elsewhere = TuiDiffJob {
            child_session: Some("sess_1".to_string()),
            place: two.place,
            job: two.job.clone(),
        };
        assert!(!elsewhere.is_for_the_patch_of(two), "another transcript");
    }

    const SIZE: (u16, u16) = (100, 40);
    const BACKGROUND: &str = "#102030";
    /// The first part of the first message, an agent's.
    const PLACE: ThoughtPlace = ThoughtPlace {
        message: 0,
        role: MessageRole::Agent,
        part: 0,
    };

    /// An application that has not been drawn yet: drawing would set the theme of the process.
    pub(crate) fn app() -> TuiApp {
        let host = TuiAppHost {
            copy_selection: Arc::new(|| -> SelectionCopyResult {
                unreachable!("nothing is copied in these tests")
            }),
            has_copyable_selection: Arc::new(|| false),
            on_exit: Arc::new(|_| {}),
            spawn: Arc::new(drop),
            redraw: Arc::new(|| {}),
            now_ms: Arc::new(|| 0),
        };
        TuiApp::new(&Arc::new(tui_options()), host, f64::from(SIZE.0))
    }

    /// Which of the draft's rows "row 0" to "row 8" a painted screen shows, and the text before
    /// and behind its cursor.
    fn draft_on_the_screen(parts: &mut TuiScreenParts, app: &TuiApp) -> (Vec<usize>, [String; 2]) {
        let made = app.view(|props| parts.node(&TuiScreen::App(props), SIZE.1, 0.0));
        let grid = paint_screen(made.node, SIZE, BACKGROUND).grid;
        let lines = grid.text_lines();
        let shown = (0..9)
            .filter(|row| {
                lines
                    .iter()
                    .any(|line| line.contains(&format!("row {row}")))
            })
            .collect();
        let (x, y) = grid.cursor().expect("a cursor on the screen");
        let line = grid.row_text(y);
        let before = line.chars().take(usize::from(x)).collect();
        let behind = line.chars().skip(usize::from(x)).collect();
        (shown, [before, behind])
    }

    #[test]
    fn the_input_box_shows_the_text_the_cursor_and_the_scroll_of_the_editor() {
        let (mut parts, app) = (TuiScreenParts::default(), app());
        let rows: Vec<String> = (0..9).map(|row| format!("row {row}")).collect();
        app.set_draft_value(&rows.join("\n"));
        let (shown, [before, _]) = draft_on_the_screen(&mut parts, &app);
        // `INPUT_MAX_EDITOR_ROWS` of them, neither more nor fewer.
        assert_eq!(shown, [3, 4, 5, 6, 7, 8], "the last rows");
        assert!(before.ends_with("row 8"), "the cursor behind the text");
        assert_eq!(parts.take_editor_change(), Some(true), "the editor came");
        assert!(parts.editor().handle().set_cursor_offset(0).is_ok());
        let (shown, [_, behind]) = draft_on_the_screen(&mut parts, &app);
        assert_eq!(shown, [0, 1, 2, 3, 4, 5], "the first rows");
        assert!(behind.starts_with("row 0"), "the cursor before the text");
        assert_eq!(parts.take_editor_change(), None, "no other editor came");
        let startup = TuiScreen::Startup(tui_startup_screen(&tui_options()));
        parts.node(&startup, SIZE.1, 0.0);
        assert_eq!(parts.take_editor_change(), Some(false), "the editor went");
    }

    fn thought(text: &str) -> Value {
        json!([{"role": "agent", "content": "", "parts": [
            {"type": "thought", "contentCharCount": 4, "status": "thought", "text": text}
        ]}])
    }

    fn patch(line: &str) -> Value {
        json!([{"role": "agent", "content": "", "parts": [{
            "type": "tool", "toolCallId": "c1", "toolName": "Edit", "status": "completed",
            "title": "Edit", "detailLines": [], "input": {"file_path": "a.rs"},
            "resultDisplay": {
                "kind": "file_diff", "filePath": "a.rs", "additions": 1, "deletions": 0,
                "lines": [], "structuredPatch": [
                    {"oldStart": 1, "oldLines": 0, "newStart": 1, "newLines": 1,
                     "lines": [format!("+{line}")]}
                ]
            }
        }]}])
    }

    /// A child session with these messages, as it was read.
    fn child(session: &str, mut messages: Value) -> Subagents {
        if let Some(display) = messages.pointer_mut("/0/parts/0/resultDisplay") {
            display.as_object_mut().expect("a display").remove("lines");
        }
        recorded_controller(&json!({
            "item": {"childSessionId": session, "subagentType": "Explore",
                     "title": "Look around", "status": "running"},
            "transcript": {"messages": messages, "liveModelText": ""}
        }))
    }

    fn with_messages<'a>(view: &AppView<'a>, messages: Value) -> AppView<'a> {
        let mut view = view.clone();
        let messages = serde_json::from_value(messages).expect("messages");
        view.transcript.messages = Cow::Owned(messages);
        view
    }

    fn with_child<'a>(view: &AppView<'a>, controller: &'a Subagents) -> AppView<'a> {
        let mut view = view.clone();
        view.subagent_view = Some(AppSubagentView {
            controller,
            copy: view.transcript.copy,
            content_width: 94,
            pending_main: false,
        });
        view
    }

    #[test]
    fn a_startup_screen_covers_the_terminal() {
        let view = tui_startup_screen(&tui_options());
        let starting = view.starting.text.clone();
        let screen = TuiScreen::Startup(view);
        let made = TuiScreenParts::default().node(&screen, SIZE.1, 0.0);
        let painted = paint_screen(made.node, SIZE, BACKGROUND);
        let lines = painted.grid.text_lines();
        let shown = lines.iter().any(|line| line.contains(&starting));
        assert!(shown, "the row that says it starts");
        let other = (0..SIZE.1)
            .flat_map(|y| painted.grid.row(y))
            .filter(|cell| cell.style.bg != terminal_color(BACKGROUND))
            .count();
        assert_eq!(other, 0, "cells without the background");
    }

    #[test]
    fn an_application_is_laid_out_over_the_whole_terminal() {
        let app = app();
        let mut parts = TuiScreenParts::default();
        let made = app.view(|props| parts.node(&TuiScreen::App(props), SIZE.1, 0.0));
        // The view alone, laid out as its own tests do it.
        let area = Rect::from_size(SIZE.0, SIZE.1);
        let mut alone = Grid::new(SIZE.0, SIZE.1);
        paint(&layout_with(&made.node, area, VIEW_LAYOUT), &mut alone);
        let painted = paint_screen(made.node, SIZE, BACKGROUND);
        assert!(!painted.tree.is_empty(), "the tree is kept");
        let owed = alone.text_lines();
        assert!(owed.iter().any(|line| !line.trim().is_empty()), "a view");
        let rows = painted.grid.text_lines();
        let differ = rows.iter().zip(&owed).filter(|(one, other)| one != other);
        let differ = differ.count();
        assert_eq!(differ, 0, "rows that differ from the view's own");
    }

    /// The wheel's map finds the content pane by one fixed id: a second node with it would take the
    /// wheel of the first. Both screens show the sidebar's directory, the other scrolling node.
    #[test]
    fn a_screen_has_one_content_pane() {
        let size = (140, SIZE.1);
        let opened = child("sess_1", thought("one"));
        let mut left = child("sess_1", thought("one"));
        left.back();
        let ids_of = |controller: &Subagents| {
            app().view(|props| {
                let mut props = *props;
                props.subagents = Some(controller);
                props.sidebar_layout = SidebarController::new(f64::from(size.0)).layout();
                let mut parts = TuiScreenParts::default();
                let made = parts.node(&TuiScreen::App(&props), size.1, 0.0);
                let tree = paint_screen(made.node, size, BACKGROUND).tree;
                let count = |id| {
                    let nodes = tree.nodes().iter();
                    nodes.filter(|node| node.id == Some(id)).count()
                };
                let child_is_shown = parts.subagent.is_some();
                (child_is_shown, count(CONTENT_PANE_ID), count(DIRECTORY_ID))
            })
        };
        assert_eq!(
            [ids_of(&left), ids_of(&opened)],
            [(false, 1, 1), (true, 1, 1)],
            "whether a child session is shown, its content panes, its directories"
        );
    }

    /// One cell of the content pane, asked behind each of three screens on one terminal.
    #[test]
    fn each_screen_replaces_the_map_of_the_mouse() {
        let opened = child("sess_1", thought("one"));
        let mut parts = TuiScreenParts::default();
        let mut under_the_mouse = |screen: &TuiScreen<'_>| {
            let made = parts.node(screen, SIZE.1, 0.0);
            parts.laid_out(&paint_screen(made.node, SIZE, BACKGROUND).tree);
            parts.mouse.at(5, 5)
        };
        app().view(|props| {
            let main = under_the_mouse(&TuiScreen::App(props));
            assert!(main == Some(TuiMouseTarget::Transcript), "the main one");
            let mut props = *props;
            props.subagents = Some(&opened);
            let child = under_the_mouse(&TuiScreen::App(&props));
            let owed = Some(TuiMouseTarget::SubagentTranscript);
            assert!(child == owed, "a child session's");
        });
        let startup = TuiScreen::Startup(tui_startup_screen(&tui_options()));
        assert!(under_the_mouse(&startup).is_none(), "no area any more");
    }

    #[test]
    fn a_transcript_keeps_its_state_while_it_is_mounted() {
        let one = child("sess_1", thought("one"));
        let two = child("sess_2", thought("two"));
        app().view(|props| {
            let main = with_messages(&app_view(props), thought("main"));
            let mut parts = TuiScreenParts::default();
            let mut show = |view: &AppView<'_>, unfold: bool| {
                parts.app_node(view, SIZE.1, 0.0);
                if unfold {
                    parts.transcript.thoughts.toggle(PLACE);
                    parts.transcript.scroll.set_follow_tail(false);
                    if let Some((_, child)) = &mut parts.subagent {
                        child.thoughts.toggle(PLACE);
                        child.scroll.set_follow_tail(false);
                    }
                }
                let kept = |parts: &TranscriptParts| {
                    let folded = ThoughtTranscriptPartViews::default().view(PLACE);
                    (
                        parts.thoughts.view(PLACE) != folded,
                        !parts.scroll.follow_tail(),
                    )
                };
                let child = parts.subagent.as_ref().map(|(_, parts)| kept(parts));
                (kept(&parts.transcript), child)
            };
            let (new, kept) = ((false, false), (true, true));
            let first = with_child(&main, &one);
            let steps = [
                ("both unfolded", show(&first, true), (kept, Some(kept))),
                ("the same again", show(&first, false), (kept, Some(kept))),
                (
                    "another child",
                    show(&with_child(&main, &two), false),
                    (kept, Some(new)),
                ),
                ("no child", show(&main, false), (kept, None)),
                (
                    "the first child again",
                    show(&first, false),
                    (kept, Some(new)),
                ),
            ];
            let wrong: Vec<_> = steps.iter().filter(|step| step.1 != step.2).collect();
            assert!(wrong.is_empty(), "{} differ: {wrong:?}", wrong.len());
        });
    }

    #[test]
    fn a_patch_gets_the_colours_that_were_asked_for_it() {
        let highlighting = ShikiHighlighting::new(Arc::new(ScriptedLibrary::default()));
        let highlighting = Arc::new(highlighting);
        let controller = child("sess_1", patch("child"));
        app().view(|props| {
            let main = with_messages(&app_view(props), patch("main"));
            let both = with_child(&main, &controller);
            let mut parts = TuiScreenParts::default();
            let jobs = parts.app_node(&both, SIZE.1, 0.0).diff_jobs;
            let asked: Vec<_> = jobs
                .iter()
                .map(|job| job.child_session.as_deref())
                .collect();
            assert_eq!(asked, [None, Some("sess_1")], "one job for each patch");
            let again = parts.app_node(&both, SIZE.1, 0.0).diff_jobs.len();
            assert_eq!(again, 0, "a patch is asked for once");

            // Whether the code of the main transcript's patch and of the child's has the library's
            // colour, behind the answer of this job. (Both transcripts are on one screen here.)
            let mut settle = |number: usize| {
                let job: &TuiDiffJob = &jobs[number];
                let colours = job.job.run(&highlighting, &CancelToken::new());
                parts.settle_diff(job, colours);
                let node = parts.app_node(&both, SIZE.1, 0.0).node;
                let grid = paint_screen(node, SIZE, BACKGROUND).grid;
                let lines = grid.text_lines();
                ["1 + main", "1 + child"].map(|text| {
                    let row = lines.iter().position(|line| line.contains(text));
                    let row = u16::try_from(row.expect("the patch's row")).expect("a row");
                    let mut cells = grid.row(row).iter();
                    cells.any(|cell| cell.style.fg == terminal_color("#112233"))
                })
            };
            assert_eq!(settle(1), [false, true], "behind the child's answer");
            assert_eq!(settle(0), [true, true], "behind the main patch's answer");
        });
    }

    #[test]
    fn the_animations_go_by_the_time_handed_in() {
        app().view(|props| {
            let mut view = app_view(props);
            let set = |view: &mut AppView<'_>, logo: bool, running: bool| {
                view.transcript.animate_empty_logo = logo;
                let AppInputArea::Composer(parts) = &mut view.input_area else {
                    panic!("the composer");
                };
                let mut found = false;
                for part in parts {
                    if let ComposerPart::ActiveStatus { active, .. } = part {
                        *active = running;
                        found = true;
                    }
                }
                assert!(found, "the status of the input");
            };
            let mut parts = TuiScreenParts::default();
            let mut show = |view: &AppView<'_>, now_ms: f64| {
                let animated = parts.app_node(view, SIZE.1, now_ms).animated;
                let time = |frame: Option<AnimationFrame>| frame.map(|frame| frame.frame_ms());
                (animated, time(parts.logo), time(parts.spinner))
            };
            let mut seen = Vec::new();
            set(&mut view, true, true);
            seen.push(show(&view, 1_000.0));
            seen.push(show(&view, 9_000.0));
            set(&mut view, false, true);
            seen.push(show(&view, 20_000.0));
            set(&mut view, false, false);
            seen.push(show(&view, 30_000.0));
            seen.push(show(&with_messages(&view, thought("main")), 40_000.0));
            let owed = [
                (true, Some(1_000.0), Some(1_000.0)),
                (true, Some(9_000.0), Some(9_000.0)),
                (true, Some(9_000.0), Some(20_000.0)),
                (false, Some(9_000.0), Some(20_000.0)),
                (false, None, Some(20_000.0)),
            ];
            assert_eq!(seen, owed);
        });
    }
}
