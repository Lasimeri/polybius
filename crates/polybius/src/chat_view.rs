//! `chat_view`: turns the conversation into a `zc-term` node tree.
//!
//! The layout follows the chat screen of the original TypeScript TUI (`packages/tui`): a
//! background-filled shell with one cell of padding, a transcript that sticks to its bottom,
//! user prompts as full-width rows on their own background and answers as plain markdown with
//! no speaker labels, thinking as a `+ Thought` row that expands, a rounded `Input` box with
//! the model line inside it, one status row under it (spinner and `esc to interrupt` on the
//! left, context size on the right), and a 42-column sidebar on terminals of 120 columns or
//! more (with the original's todo section). Colours come from the ported theme tokens.
//!
//! BRIEF-19, the read-only view of a subagent's transcript (the original's
//! `SubagentTranscriptView`, pinned by lanes/t3/child_view_probe.ts): opened by a click on the
//! sidebar's subagent (either of its rows) or by `/agents N` (the screen's keyboard route, a
//! deviation: the original opens it by a click only, and the screen's mouse can be switched off
//! with F2); it replaces the main column with three header rows (a fourth, the warning, while
//! a bottom panel waits for the user) over the child's transcript in its own scroll view.
//! Deviations: the reopened child shows its saved answer (the original shows none under a model
//! that does not stream: the coordinator's accepted deviation); the view loads synchronously, so
//! `Loading subagent output...` is never shown; the ended list is not paged (`Load more`); the
//! original's selection copy (Ctrl+C, Ctrl+Y) copies nothing (the screen draws no selection);
//! F2 works in the view (the screen's mouse switch has no counterpart in the original).
//!
//! The `/resume` menu (the user's order of 2026-12-02; the original's `SelectionPanel` with
//! `placement: "composer"`, pinned by lanes/t3/resume_menu_frames_probe.ts): [`Ui::resume_menu`]
//! is drawn above the input box, which stays, as a square-cornered accent box titled `Resume
//! Session` with one cell of padding, eleven rows high, then one row of margin. Two deviations,
//! both the coordinator's order: the row of the session the screen shows ends its name with
//! [`CURRENT_SESSION_MARK`] (the original marks none); where the helper line wraps (content
//! narrower than its 72 columns) the box keeps the five rows of the list and drops the prompt
//! row (the original lays the wrapped helper over the prompt row, frame E1 of the probe:
//! `filter:a-s|sType to filter, ...`).

use std::collections::BTreeSet;

use zc_contracts::compact::index::CompactTimelineStatus;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_term::cell::{Color, Style};
use zc_term::event::{KeyCode, Mods};
use zc_term::layout::layout;
use zc_term::node::{Border, Edges, Node, NodeId, Rect, Size};
use zc_term::theme::{Role, Theme};
use zc_term::widgets::scroll::ScrollState;
use zc_term::widgets::textarea::TextArea;
use zc_term::wrap::{self, Line, Span, WrapMode};
use zc_tui::app_locale::default_tui_copy;
use zc_tui::app_mode_command::{filter_mode_options, mode_command_query, mode_description};
use zc_tui::app_model::{QueuedInput, SelectionState, TimelineMessage, TimelineStatus};
use zc_tui::app_queued_inputs::{QueuedInputPanel, queued_input_panel};
use zc_tui::app_selection_panel::{
    CHOICE_PANEL_HEIGHT, FittedSelectionRow, PANEL_CHROME_ROWS as SELECTION_CHROME_ROWS,
    SELECTION_ROW_DETAIL_GAP_WIDTH, SelectionPanelRow, primary_column_budget, selection_panel,
};
use zc_tui::app_sidebar::{SidebarTone, todo_lines};
use zc_tui::app_sidebar_subagents::{SubagentsSectionClick, SubagentsSectionView};
use zc_tui::app_subagent_view::{SubagentViewClick, SubagentViewRow};
use zc_tui::app_terminal_width::{display_width, truncate_display};
use zc_tui::theme::PaletteColor;

use crate::chat_compact::separator_row;
use crate::chat_mcp::{SidebarLine, SidebarTone as McpTone};
use crate::chat_state::{Conversation, Item, Phase, Reply, compact_count, seconds};
use crate::chat_subagent::{SubagentRow, SubagentRowStatus};
use crate::chat_tool_view::reply_rows;

/// The id of the transcript's scroll node (for `LayoutTree::scroll_metrics`).
pub const TRANSCRIPT: NodeId = NodeId(1);
/// The id of the child view's transcript scroll node (BRIEF-19).
pub const CHILD_TRANSCRIPT: NodeId = NodeId(2);
/// The id of the child view's header rows (back row, title, read-only row, warning row).
pub const CHILD_HEADER: NodeId = NodeId(3);
/// The id of the sidebar (its clickable subagent rows).
pub const SIDEBAR: NodeId = NodeId(4);
/// The sidebar's width, as in the original.
pub const SIDEBAR_WIDTH: u16 = 42;
/// From this terminal width on the sidebar is shown, as in the original.
pub const SIDEBAR_BREAKPOINT: u16 = 120;
/// The editor shows between this many rows
pub const EDITOR_MIN_ROWS: u16 = 2;
/// and this many.
pub const EDITOR_MAX_ROWS: u16 = 6;

/// The spinner of the original status row (one frame every 80 ms).
pub const SPINNER_FRAMES: [&str; 10] = [
    "\u{280b}", "\u{2819}", "\u{2839}", "\u{2838}", "\u{283c}", "\u{2834}", "\u{2826}", "\u{2827}",
    "\u{2807}", "\u{280f}",
];
/// Milliseconds per spinner frame.
pub const SPINNER_FRAME_MS: u64 = 80;

/// The slash commands of the chat screen: name and what it does.
pub const COMMANDS: [(&str, &str); 23] = [
    ("/clear", "start a new session (alias of /new)"),
    ("/model", "show the models, or switch: /model <id>"),
    (
        "/mode",
        "Show or switch permission mode: build, edit, plan, yolo, or guarded",
    ),
    (
        "/yolo",
        "yolo on or off (f5): tool calls run without asking, dangerous commands still ask",
    ),
    (
        "/system",
        "show the instructions; /system reload, or a custom system prompt: /system <text>",
    ),
    ("/copy", "copy the last answer to the clipboard"),
    ("/retry", "send the last prompt again"),
    ("/new", "start a new session"),
    (
        "/resume",
        "list the saved sessions of this directory, or reopen one: /resume <id>",
    ),
    (
        "/continue",
        "reopen the newest saved session of this directory, or /continue <id>",
    ),
    (
        "/rewind",
        "list the checkpoints, or restore the files of one: /rewind <id> or /rewind latest",
    ),
    (
        "/fork",
        "list the checkpoints, or continue in a new session from one: /fork <id> or latest",
    ),
    (
        "/compact",
        "Compact the current conversation: /compact [instructions]",
    ),
    ("/compress", "alias of /compact"),
    (
        "/autocompact",
        "automatic compaction: show it, or set it: /autocompact 75|80|90|95|off",
    ),
    (
        "/permissions",
        "the tools always allowed in this project; /permissions remove TOOL takes one back",
    ),
    // R26 item 5: the original's summary (`chat_mcp::MCP_HELP_LINE`) and its arguments.
    (
        "/mcp",
        "Show or manage MCP servers: /mcp [list|status|connect|disconnect]",
    ),
    (
        "/memory",
        "the built-in memory: /memory, WORDS, search WORDS, all WORDS, sessions, remember TEXT, last",
    ),
    // BRIEF-19: the keyboard route to a subagent's view (the screen's own; the original opens
    // it by a click only).
    (
        "/agents",
        "list the subagents of this session, or view one read-only: /agents N (esc returns)",
    ),
    // R-CFG-10: the original's command (alias /language), saved in the user file.
    (
        "/locale",
        "show the UI locale, or save one: /locale auto|en-US|zh-CN|fa-IR (alias /language)",
    ),
    // R-CFG-13: the original's command (alias /variant) for a configured model, saved as the
    // personal file's default selection.
    (
        "/effort",
        "show the reasoning efforts, or switch and save one: /effort <level> (alias /variant)",
    ),
    ("/help", "list commands and keys"),
    ("/quit", "leave"),
];

/// What the screen shows besides the conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Ui {
    /// Thinking text is expanded (F3 flips this for every reply).
    pub show_reasoning: bool,
    /// The turns whose thought row was flipped on its own, against [`Ui::show_reasoning`]
    /// (a click on the row, as in the original).
    pub toggled: BTreeSet<u64>,
    /// The selected row of the command panel (clamped to the rows it has).
    pub command_index: usize,
    /// The command panel was closed with Escape for the text now in the input.
    pub command_dismissed: bool,
    /// The user wants the sidebar (it still needs [`SIDEBAR_BREAKPOINT`] columns).
    pub sidebar: bool,
    /// The mouse wheel scrolls (false: the terminal's own text selection works).
    pub mouse_scroll: bool,
    /// The spinner frame to draw.
    pub spinner: usize,
    /// Milliseconds since the running turn was sent, in steps of a tenth of a second.
    pub elapsed_ms: Option<u64>,
    /// Seconds since the running turn was sent.
    pub elapsed_s: Option<u64>,
    /// The newest letters of the stream the square has reached, oldest first. The loop
    /// feeds it letter by letter, so that every generated letter lights its cell in turn.
    pub glow: Option<String>,
    /// A short message for the status row (for example after a copy).
    pub flash: Option<String>,
    /// A panel drawn in place of the input box (the approval and question panels): while it
    /// is set, the input box is not drawn.
    pub panel: Option<BottomPanel>,
    /// The names of the tools the model is offered (named on the empty screen).
    pub tools: Vec<String>,
    /// The session's permission mode (the input box's title, the sidebar, the mode list).
    pub mode: CollaborationMode,
    /// The built-in memory's state for the sidebar (`on, N memories` or `off: <reason>`).
    pub memory: String,
    /// Prompts sent with Enter while a turn runs, oldest first: the original's queue panel
    /// above the input box (`zc_tui::app_queued_inputs`).
    pub queued: Vec<String>,
    /// R26 item 6: the lines of the sidebar's `MCP` section (`chat_mcp::McpSession::
    /// sidebar_lines`); empty while the session has no MCP (the section is then left out).
    pub mcp: Vec<SidebarLine>,
    /// BRIEF-19: the read-only view of a subagent's transcript, while one is open (it replaces
    /// the main column).
    pub child_view: Option<ChildView>,
    /// The sidebar's ended subagents are listed (a click on `Ended (n)` flips it).
    pub subagents_ended_open: bool,
    /// (lane t18 run 15) The subagents of the ported runtime (`--runtime`) as the port of the
    /// original's interface draws them; `None` on the screen's own loop, whose rows are
    /// `Conversation::subagents`.
    pub runtime_subagents: Option<RuntimeSubagents>,
    /// BRIEF-22 step 0: the original's instruction files the turns send besides the screen's
    /// home file (`chat::sent_instruction_files`), named by the sidebar's `instructions` line
    /// after the home file. Empty without them.
    pub instruction_files: Vec<InstructionFile>,
    /// R-CFG-13: the active `provider/model (level)` of a session on a configured model
    /// (`chat::selection_label`), shown by the sidebar's `model` row and the input box's footer
    /// instead of the model id; `None` on the screen's own endpoint.
    pub selection: Option<String>,
    /// The open `/resume` menu (`chat::resume_menu_command`, `chat::resume_menu_key`): drawn
    /// above the input box while no other panel replaces the box.
    pub resume_menu: Option<ResumeMenu>,
}

/// The open `/resume` menu: the original's selection state (the CLI's `buildSessionSelection`,
/// `chat::resume_selection`) and the session the screen shows when it opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeMenu {
    /// The rows, the filter, the selected row.
    pub state: SelectionState,
    /// The id of the session the screen shows: its row carries [`CURRENT_SESSION_MARK`] (a
    /// deviation, the coordinator's order; the original marks no row).
    pub current: String,
}

/// What follows the name of the current session's row in the `/resume` menu (muted, the mode
/// list's `  current` marker). The name is cut to leave room for it.
pub const CURRENT_SESSION_MARK: &str = "  current";

/// One instruction file a turn sends, as the sidebar names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstructionFile {
    /// The file's short name (`~/.polybius/AGENTS.md`, `AGENTS.md`).
    pub label: String,
    /// Its characters.
    pub chars: u64,
}

/// The value of the sidebar's `instructions` line for `files` in `width` columns: one file is
/// `<name>, <size> chars`; several are their names and size, else their names, else, where the
/// line is too short for the names, `<n> files, <size> chars`. `none` without a file.
pub fn instructions_value(files: &[InstructionFile], width: usize) -> String {
    let chars = compact_count(files.iter().map(|file| file.chars).sum());
    let names = files
        .iter()
        .map(|file| file.label.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    match files.len() {
        0 => "none".to_string(),
        1 => format!("{names}, {chars} chars"),
        count => [format!("{names}, {chars} chars"), names]
            .into_iter()
            .find(|value| value.chars().count() <= width)
            .unwrap_or_else(|| format!("{count} files, {chars} chars")),
    }
}

/// The open view of one subagent's transcript (the original's `SubagentTranscriptView`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildView {
    /// The agent id.
    pub agent_id: String,
    /// The view's own scroll position (the main transcript keeps its own).
    pub scroll: ScrollState,
    /// Why the saved transcript could not be loaded (`Subagent output unavailable.` and Retry).
    pub error: Option<String>,
}

impl ChildView {
    /// The view of `agent_id`, following its newest row.
    pub fn new(agent_id: &str) -> ChildView {
        ChildView {
            agent_id: agent_id.to_string(),
            scroll: ScrollState::following(),
            error: None,
        }
    }
}

/// (lane t18 run 15) What the port of the original's subagent chain draws on the runtime path
/// (`zc_tui::app_sidebar_subagents`, `zc_tui::app_subagent_view`).
#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeSubagents {
    /// The sidebar's section; `None` while the session has no subagent (the screen leaves the
    /// section out then, on both paths).
    pub section: Option<SubagentsSectionView>,
    /// The open view.
    pub view: Option<RuntimeSubagentView>,
}

/// The open view of a subagent on the runtime path.
#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeSubagentView {
    /// The rows above the body.
    pub rows: Vec<SubagentViewRow>,
    /// The body's rows, wrapped to the text width.
    pub body: Vec<Line>,
    /// The body's row a click on which does something.
    pub body_click: Option<(usize, SubagentViewClick)>,
}

/// The theme's role of a palette colour of the ported views.
pub fn palette_role(color: PaletteColor) -> Role {
    match color {
        PaletteColor::Accent => Role::Accent,
        PaletteColor::Background => Role::Background,
        PaletteColor::Border => Role::Border,
        PaletteColor::Danger => Role::Error,
        PaletteColor::Muted => Role::TextMuted,
        PaletteColor::Panel => Role::BackgroundPanel,
        PaletteColor::PanelAlt => Role::BackgroundElement,
        PaletteColor::Success => Role::Success,
        PaletteColor::Text => Role::Text,
        PaletteColor::UserMessageBackground => Role::BackgroundMessageUser,
        PaletteColor::Warning => Role::Warning,
    }
}

/// What a mouse click hits (BRIEF-19, [`click_target`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClickTarget {
    /// (lane t18 run 15) A row of the runtime path's sidebar section.
    RuntimeSection(SubagentsSectionClick),
    /// (lane t18 run 15) A row of the runtime path's subagent view.
    RuntimeView(SubagentViewClick),
    /// A subagent of the sidebar (either of its two rows): opens its view.
    Subagent(String),
    /// The sidebar's `Ended (n)` row: lists or folds the ended subagents.
    EndedToggle,
    /// The view's back row `\u{2190} Main conversation`.
    Back,
    /// The view's warning row (the main conversation waits for the user): back as well.
    PendingMain,
    /// The view's Retry row under a failed load.
    Retry,
}

/// The queue panel of `queued` for an input box `inner` columns wide (the rows fit inside the
/// box: its width minus border and padding).
fn queue_panel_of(queued: &[String], inner: usize) -> Option<QueuedInputPanel> {
    let inputs: Vec<QueuedInput> = queued
        .iter()
        .enumerate()
        .map(|(index, text)| QueuedInput {
            id: index.to_string(),
            text: text.clone(),
        })
        .collect();
    queued_input_panel(&inputs, Some(inner.saturating_sub(4)), default_tui_copy()).map(
        |mut panel| {
            panel.hint = QUEUE_HINT.to_string();
            panel
        },
    )
}

/// The queue panel's hint. A DELIBERATE DIFFERENCE from the original's `Submitted after the next
/// tool call.`: the original steers a queued input into the running turn after its next tool
/// call; this screen submits the oldest queued input when the turn ends.
pub const QUEUE_HINT: &str = "Submitted when the current turn ends.";

/// The queue panel: the hint, the numbered inputs, `+ n more queued` (QueuedInputPanel's
/// colours: muted hint, accent index, text).
fn queue_panel(panel: &QueuedInputPanel, theme: &Theme) -> Node {
    let muted = theme.style(Role::TextMuted);
    let mut lines = vec![Line::new(vec![Span::new(panel.hint.clone(), muted)])];
    for row in &panel.rows {
        lines.push(Line::new(vec![
            Span::new(row.index_label.clone(), theme.style(Role::Accent)),
            Span::new(row.text.clone(), theme.style(Role::Text)),
        ]));
    }
    if let Some(more) = &panel.more {
        lines.push(Line::new(vec![Span::new(more.clone(), muted)]));
    }
    Node::boxed(Border::Rounded, Node::lines(lines).pad_xy(1, 0))
        .title(vec![Span::new(
            panel.title.clone(),
            theme.style(Role::Border),
        )])
        .border_style(theme.style(Role::Border))
        .fill(theme.style(Role::BackgroundPanel))
}

/// A panel in place of the input box, drawn as the original's approval panel: a rounded box
/// with a title and one cell of padding all round, and its rows, each word-wrapped to the
/// content width ([`panel_content_width`]) in the screen rows it was given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BottomPanel {
    /// The title in the top border (`Approval required: Write`).
    pub title: String,
    /// The border's role (the original uses the warning colour for approvals).
    pub border: Role,
    /// The rows.
    pub rows: Vec<PanelRow>,
    /// The text of the status row while the panel is shown (`Approval required for Write.`).
    pub status: Option<String>,
}

/// One row of a [`BottomPanel`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelRow {
    /// The text.
    pub text: String,
    /// Its role.
    pub role: Role,
    /// The screen rows it takes (the wrapped text is cut or padded to this many).
    pub height: u16,
}

/// Rows of a [`BottomPanel`] around its content: the border and the padding, above and below.
pub const PANEL_CHROME_ROWS: u16 = 4;

impl BottomPanel {
    /// The height of the box.
    pub fn height(&self) -> u16 {
        self.rows
            .iter()
            .fold(PANEL_CHROME_ROWS, |sum, row| sum.saturating_add(row.height))
    }
}

/// The columns of text inside a [`BottomPanel`] on a screen `cols` wide (the box takes the
/// width of the input box; its border and padding take four).
pub fn panel_content_width(cols: u16, sidebar: bool) -> usize {
    metrics(cols, sidebar).bottom.saturating_sub(4)
}

impl Default for Ui {
    fn default() -> Ui {
        Ui {
            show_reasoning: false,
            toggled: BTreeSet::new(),
            command_index: 0,
            command_dismissed: false,
            sidebar: true,
            mouse_scroll: true,
            spinner: 0,
            elapsed_ms: None,
            elapsed_s: None,
            glow: None,
            flash: None,
            panel: None,
            tools: Vec::new(),
            mode: CollaborationMode::Build,
            memory: "off".to_string(),
            queued: Vec::new(),
            mcp: Vec::new(),
            child_view: None,
            subagents_ended_open: false,
            runtime_subagents: None,
            instruction_files: Vec::new(),
            selection: None,
            resume_menu: None,
        }
    }
}

impl Ui {
    /// True when the thinking text of `turn` is unfolded.
    pub fn expanded(&self, turn: u64) -> bool {
        self.show_reasoning != self.toggled.contains(&turn)
    }

    /// Flips the thought row of one turn.
    pub fn toggle(&mut self, turn: u64) {
        if !self.toggled.remove(&turn) {
            self.toggled.insert(turn);
        }
    }

    /// Flips every thought row (F3); rows flipped on their own follow the new setting.
    pub fn toggle_all(&mut self) {
        self.show_reasoning = !self.show_reasoning;
        self.toggled.clear();
    }
}

/// Everything one frame is built from.
pub struct Frame<'a> {
    /// The conversation.
    pub chat: &'a Conversation,
    /// The editor.
    pub composer: &'a TextArea,
    /// The transcript's scroll position.
    pub scroll: &'a ScrollState,
    /// The colours.
    pub theme: &'a Theme,
    /// The view switches.
    pub ui: &'a Ui,
    /// The endpoint's host, for display.
    pub host: &'a str,
    /// Terminal columns.
    pub cols: u16,
    /// Terminal rows.
    pub rows: u16,
}

/// The widths one frame works with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    /// The sidebar is drawn.
    pub sidebar: bool,
    /// Columns inside the shell padding of the main column.
    pub inner: usize,
    /// Columns transcript text is wrapped to.
    pub text: usize,
    /// The square is drawn right of the input box.
    pub logo: bool,
    /// Columns of the input box and the status row.
    pub bottom: usize,
    /// Columns of the editor.
    pub editor: usize,
}

/// Works out the widths for a terminal `cols` wide.
pub fn metrics(cols: u16, want_sidebar: bool) -> Metrics {
    let sidebar = want_sidebar && cols >= SIDEBAR_BREAKPOINT;
    let side = if sidebar {
        usize::from(SIDEBAR_WIDTH) + 1
    } else {
        0
    };
    // Shell padding of one cell on each side.
    let inner = usize::from(cols).saturating_sub(side + 2).max(8);
    let logo = inner >= LOGO_MIN_INNER;
    let bottom = if logo {
        inner - usize::from(LOGO_WIDTH)
    } else {
        inner
    };
    Metrics {
        sidebar,
        inner,
        // Transcript content padding of one cell on each side, one column for the scrollbar.
        text: inner.saturating_sub(3).max(4),
        logo,
        bottom,
        // The input box: border and one cell of padding on each side.
        editor: bottom.saturating_sub(4).max(4),
    }
}

/// The node tree of one frame: the main column (while a subagent's view is open, the view in its
/// place), then the sidebar.
pub fn build(frame: &Frame<'_>) -> Node {
    let m = metrics(frame.cols, frame.ui.sidebar);
    let main = match &frame.ui.child_view {
        Some(view) => child_view(frame, view, m),
        None => main_column(frame, m),
    };
    let root = if m.sidebar {
        Node::row(vec![
            main,
            Node::spacer().width(Size::Fixed(1)),
            sidebar(frame).width(Size::Fixed(SIDEBAR_WIDTH)).id(SIDEBAR),
        ])
    } else {
        Node::row(vec![main])
    };
    root.fill(frame.theme.style(Role::Background))
}

/// The main column: the transcript over the command bar (panels, input box, status row, square).
fn main_column(frame: &Frame<'_>, m: Metrics) -> Node {
    let theme = frame.theme;
    let editor_rows = frame
        .composer
        .desired_rows(m.editor, EDITOR_MIN_ROWS, EDITOR_MAX_ROWS);
    let (suggestions, selected) = open_suggestions(&frame.composer.text(), frame.ui);
    let panel_rows = if suggestions.is_empty() {
        0
    } else {
        suggestions.len().min(COMMAND_VISIBLE) as u16 + 2
    };
    // The input box (editor + frame + model line), or the panel that replaces it (rows +
    // frame).
    let box_rows = match &frame.ui.panel {
        Some(panel) => panel.height(),
        None => editor_rows + 3,
    };
    // The queue panel over the input box, with its row of margin.
    let queue = queue_panel_of(&frame.ui.queued, m.bottom);
    let queue_rows = queue.as_ref().map_or(0, |panel| {
        u16::try_from(panel.height + 1).unwrap_or(u16::MAX)
    });
    // The `/resume` menu above them, with its row of margin, while the input box is drawn (an
    // approval or a server's question replaces the box and hides the menu, as the original's
    // action panel hides its composer area).
    let menu = frame
        .ui
        .resume_menu
        .as_ref()
        .filter(|_| frame.ui.panel.is_none());
    let menu_rows = menu.map_or(0, |_| {
        u16::try_from(CHOICE_PANEL_HEIGHT + 1).unwrap_or(u16::MAX)
    });
    // Shell padding (2), margin under the transcript (1), the panels, the box, status row (1),
    // transcript content padding (2).
    let fixed = 2 + 1 + menu_rows + panel_rows + queue_rows + box_rows + 1 + 2;
    let viewport = usize::from(frame.rows.saturating_sub(fixed));

    let lines = if frame.chat.items.is_empty() {
        empty_lines(frame.chat, &frame.ui.tools, m.text, viewport, theme)
    } else {
        transcript_lines(frame.chat, m.text, theme, frame.ui)
    };
    let transcript = Node::scroll(
        frame.scroll,
        Node::lines(lines).padding(Edges {
            top: 1,
            right: 1,
            bottom: 1,
            left: 1,
        }),
    )
    .id(TRANSCRIPT)
    .scrollbar(
        theme.style(Role::ScrollTrack),
        theme.style(Role::ScrollThumb),
    )
    .flex(1);

    // The command bar: the input box over the status row, and the square to their right.
    // The square's row of column numbers stands beside the margin row above the box.
    let bar_rows = menu_rows + panel_rows + queue_rows + box_rows + 1;
    let mut bar = vec![Node::spacer().height(Size::Fixed(1))];
    // The original's composer area: the selection panel first, then the suggestion panels.
    if let Some(menu) = menu {
        bar.push(resume_menu_panel(menu, m.bottom, theme).height(Size::Fixed(menu_rows - 1)));
        bar.push(Node::spacer().height(Size::Fixed(1)));
    }
    if !suggestions.is_empty() {
        let current_mode = mode_command_query(&frame.composer.text()).map(|_| frame.ui.mode);
        bar.push(
            command_panel(&suggestions, selected, m.bottom, theme, current_mode)
                .height(Size::Fixed(panel_rows)),
        );
    }
    // The original's order: the suggestion panels, the queue panel, the input pane.
    if let Some(panel) = &queue {
        bar.push(queue_panel(panel, theme).height(Size::Fixed(queue_rows - 1)));
        bar.push(Node::spacer().height(Size::Fixed(1)));
    }
    match &frame.ui.panel {
        Some(panel) => bar.push(bottom_panel(panel, m.bottom, theme).height(Size::Fixed(box_rows))),
        None => bar.push(input_box(frame, &m, editor_rows)),
    }
    bar.push(status_row(frame, m.bottom).height(Size::Fixed(1)));
    let mut bar_row = vec![Node::column(bar).flex(1)];
    if m.logo {
        bar_row.push(logo(frame, usize::from(bar_rows) + 1).width(Size::Fixed(LOGO_WIDTH)));
    }
    Node::column(vec![
        transcript,
        Node::row(bar_row).height(Size::Fixed(bar_rows + 1)),
    ])
    .pad(1)
    .flex(1)
}

/// BRIEF-19: the read-only view of a subagent's transcript in place of the main column (the
/// original's `SubagentTranscriptView`, lanes/t3/child_view_probe.ts frames A2 to B1, R3): the
/// back row (accent), `<title> \u{b7} <status>` (truncated to the column), `Read-only \u{b7} Esc
/// to return` (muted), the warning row while the main conversation waits for the user (a bottom
/// panel is open), then the child's transcript in its own scroll view. The transcript, panels,
/// queue, input box, status row and square are not drawn.
fn child_view(frame: &Frame<'_>, view: &ChildView, m: Metrics) -> Node {
    let theme = frame.theme;
    let labels = &default_tui_copy().sidebar.subagents;
    let row = frame
        .chat
        .subagents
        .iter()
        .find(|row| row.agent_id == view.agent_id);
    let title = row.map_or(view.agent_id.as_str(), |row| row.description.as_str());
    let status = row.map_or(labels.status.lost, |row| subagent_status_label(row.status));
    let mut header = vec![
        Line::plain(labels.back.to_string(), theme.style(Role::Accent)),
        Line::plain(
            wrap::truncate_with_ellipsis(&format!("{title} \u{b7} {status}"), m.inner),
            theme.style(Role::Text),
        ),
        Line::plain(labels.readonly.to_string(), theme.style(Role::TextMuted)),
    ];
    // `pendingMain`: an approval or a selection waits (the `/resume` menu is one).
    if frame.ui.panel.is_some() || frame.ui.resume_menu.is_some() {
        header.push(Line::plain(
            wrap::truncate_with_ellipsis(labels.pending_main, m.inner),
            theme.style(Role::Warning),
        ));
    }
    let mut lines = None;
    if let Some(runtime) = runtime_view(frame) {
        header = runtime
            .rows
            .iter()
            .map(|row| {
                Line::plain(
                    wrap::truncate_with_ellipsis(&row.text, m.inner),
                    theme.style(palette_role(row.fg)),
                )
            })
            .collect();
        lines = Some(runtime.body.clone());
    }
    let header_rows = u16::try_from(header.len()).unwrap_or(4);
    let lines = lines.unwrap_or_else(|| child_view_lines(frame, view, m.text));
    let body = Node::scroll(
        &view.scroll,
        Node::lines(lines).padding(Edges {
            top: 1,
            right: 1,
            bottom: 1,
            left: 1,
        }),
    )
    .id(CHILD_TRANSCRIPT)
    .scrollbar(
        theme.style(Role::ScrollTrack),
        theme.style(Role::ScrollThumb),
    )
    .flex(1);
    Node::column(vec![
        Node::lines(header)
            .id(CHILD_HEADER)
            .height(Size::Fixed(header_rows)),
        body,
    ])
    .pad(1)
    .flex(1)
}

/// The runtime path's open view.
fn runtime_view<'a>(frame: &Frame<'a>) -> Option<&'a RuntimeSubagentView> {
    frame.ui.runtime_subagents.as_ref()?.view.as_ref()
}

/// (lane t18 run 15) The transcript rows of a subagent on the runtime path, its thoughts folded
/// or not by the screen's switch (F3).
pub fn subagent_transcript_lines(
    child: &Conversation,
    width: usize,
    theme: &Theme,
    show_reasoning: bool,
) -> Vec<Line> {
    transcript_with(child, width, theme, &|_| show_reasoning).0
}

/// The rows of the child view's body: the child's transcript (`No output yet.` while it has
/// none), or the failed load's text and the Retry row (the last row).
fn child_view_lines(frame: &Frame<'_>, view: &ChildView, width: usize) -> Vec<Line> {
    let theme = frame.theme;
    let labels = &default_tui_copy().sidebar.subagents;
    if let Some(error) = &view.error {
        let mut lines = wrap::wrap(
            &[Span::new(
                format!("{} {error}", labels.unavailable),
                theme.style(Role::Error),
            )],
            width,
        );
        lines.push(Line::plain(
            labels.retry.to_string(),
            theme.style(Role::Accent),
        ));
        return lines;
    }
    match frame.chat.child_transcripts.get(&view.agent_id) {
        // A thought row of the child follows the screen's switch (F3) only: the rows flipped
        // on their own are the main transcript's.
        Some(child) if !child.items.is_empty() => {
            transcript_with(child, width, theme, &|_| frame.ui.show_reasoning).0
        }
        _ => vec![Line::plain(
            labels.empty_output.to_string(),
            theme.style(Role::TextMuted),
        )],
    }
}

/// The label of a subagent's state (the original's `copy.sidebar.subagents.status`).
pub fn subagent_status_label(status: SubagentRowStatus) -> &'static str {
    let labels = &default_tui_copy().sidebar.subagents.status;
    match status {
        SubagentRowStatus::Running => labels.running,
        SubagentRowStatus::Completed => labels.success,
        SubagentRowStatus::Failed => labels.failed,
        SubagentRowStatus::Cancelled => labels.cancelled,
        SubagentRowStatus::Lost => labels.lost,
    }
}

/// The session's subagents in the sidebar's order: the running ones, then the ended ones
/// (oldest first in each; `/agents` numbers them so).
pub fn subagent_order(chat: &Conversation) -> Vec<&SubagentRow> {
    let running = |row: &&SubagentRow| row.status == SubagentRowStatus::Running;
    let mut order: Vec<&SubagentRow> = chat.subagents.iter().filter(running).collect();
    order.extend(chat.subagents.iter().filter(|row| !running(row)));
    order
}

/// What a mouse click at (`x`, `y`) of `frame` hits (BRIEF-19): a sidebar subagent (either of
/// its rows), the sidebar's `Ended (n)` row, the child view's back row or warning row, or its
/// Retry row. `None` for anything else.
pub fn click_target(frame: &Frame<'_>, x: u16, y: u16) -> Option<ClickTarget> {
    let tree = layout(&build(frame), Rect::from_size(frame.cols, frame.rows));
    let (x, y) = (i32::from(x), i32::from(y));
    // The row of the node `id` under the click, `skip` rows of padding above its first row.
    let row_in = |id: NodeId, skip: i32| -> Option<usize> {
        let rect = tree.rect_of(id)?;
        if !rect.contains(x, y) {
            return None;
        }
        usize::try_from(y - rect.y - skip).ok()
    };
    if let Some(line) = row_in(SIDEBAR, 1) {
        return sidebar_lines(frame)
            .1
            .into_iter()
            .find_map(|(row, target)| (row == line).then_some(target));
    }
    let view = frame.ui.child_view.as_ref()?;
    if let Some(runtime) = runtime_view(frame) {
        let click = match (row_in(CHILD_HEADER, 0), row_in(CHILD_TRANSCRIPT, 1)) {
            (Some(line), _) => runtime.rows.get(line)?.click,
            (None, Some(line)) => runtime
                .body_click
                .filter(|(row, _)| *row == line + view.scroll.offset())
                .map(|(_, click)| click),
            (None, None) => None,
        };
        return click.map(ClickTarget::RuntimeView);
    }
    if let Some(line) = row_in(CHILD_HEADER, 0) {
        return match line {
            0 => Some(ClickTarget::Back),
            3 => Some(ClickTarget::PendingMain),
            _ => None,
        };
    }
    if view.error.is_some()
        && let Some(line) = row_in(CHILD_TRANSCRIPT, 1)
    {
        let width = metrics(frame.cols, frame.ui.sidebar).text;
        let retry = child_view_lines(frame, view, width).len().saturating_sub(1);
        return (line + view.scroll.offset() == retry).then_some(ClickTarget::Retry);
    }
    None
}

/// The transcript as wrapped rows `width` columns wide.
pub fn transcript_lines(chat: &Conversation, width: usize, theme: &Theme, ui: &Ui) -> Vec<Line> {
    transcript(chat, width, theme, ui).0
}

/// The turn whose thought row is row `line` of the transcript, when that row is one.
pub fn thought_row_at(
    chat: &Conversation,
    width: usize,
    theme: &Theme,
    ui: &Ui,
    line: usize,
) -> Option<u64> {
    transcript(chat, width, theme, ui)
        .1
        .into_iter()
        .find_map(|(row, turn)| (row == line).then_some(turn))
}

/// The transcript rows, and for every thought row its index and its turn.
fn transcript(
    chat: &Conversation,
    width: usize,
    theme: &Theme,
    ui: &Ui,
) -> (Vec<Line>, Vec<(usize, u64)>) {
    transcript_with(chat, width, theme, &|id| ui.expanded(id))
}

/// [`transcript`] with `expanded` deciding which thought rows are unfolded.
fn transcript_with(
    chat: &Conversation,
    width: usize,
    theme: &Theme,
    expanded: &dyn Fn(u64) -> bool,
) -> (Vec<Line>, Vec<(usize, u64)>) {
    let mut out = Vec::new();
    let mut thoughts = Vec::new();
    for item in &chat.items {
        match item {
            Item::User(text) => user_rows(&mut out, text, width, theme),
            // Model-only: a notice turn shows its reply, not the notice (R14); so does a
            // subagent response turn (`visibility: "model-only"`).
            Item::TaskNotice(_) | Item::SubagentMessage(_) => {}
            Item::Reply(reply) => {
                reply_rows(&mut out, &mut thoughts, reply, width, theme, expanded);
            }
            Item::Notice { text, error } => notice_rows(&mut out, text, *error, width, theme),
            Item::Compaction(entry) => {
                out.push(compaction_row(&entry.timeline, width, theme));
                out.push(Line::empty());
            }
        }
    }
    // The last margin row is not needed under the newest row.
    if out.last().is_some_and(Line::is_blank) {
        out.pop();
    }
    (out, thoughts)
}

/// The rows of a line from the program (`error`: it reports a failure) and one row of margin.
pub(crate) fn notice_rows(
    out: &mut Vec<Line>,
    text: &str,
    error: bool,
    width: usize,
    theme: &Theme,
) {
    let role = if error { Role::Error } else { Role::Warning };
    indented(
        out,
        wrap::wrap(
            &[Span::new(text.to_string(), theme.style(role))],
            row_width(width),
        ),
    );
    out.push(Line::empty());
}

/// The separator row of a context compaction entry (the original's `CompactTimelineRow`): one
/// cell of padding, then `chat_compact::separator_row` for the transcript's width; failed in the
/// warning colour, running in the accent colour, the rest muted.
pub fn compaction_row(timeline: &TimelineMessage, width: usize, theme: &Theme) -> Line {
    let status = match timeline.status {
        TimelineStatus::Started => CompactTimelineStatus::Started,
        TimelineStatus::Retrying => CompactTimelineStatus::Retrying,
        TimelineStatus::Skipped => CompactTimelineStatus::Skipped,
        TimelineStatus::Completed => CompactTimelineStatus::Completed,
        TimelineStatus::Failed => CompactTimelineStatus::Failed,
        TimelineStatus::Interrupted => CompactTimelineStatus::Interrupted,
    };
    let role = match timeline.status {
        TimelineStatus::Failed => Role::Warning,
        TimelineStatus::Started | TimelineStatus::Retrying => Role::Accent,
        _ => Role::TextMuted,
    };
    let text = separator_row(
        status,
        timeline.attempt.map(i64::from),
        timeline.max_attempts.map(i64::from),
        timeline.command.as_deref(),
        width,
    );
    Line::new(vec![
        Span::new(" ", theme.style(Role::Text)),
        Span::new(text, theme.style(role)),
    ])
}

/// Columns of text inside a row (one cell of padding on each side).
fn row_width(width: usize) -> usize {
    width.saturating_sub(2).max(1)
}

/// A user prompt: a full-width band on the user-message background with one row of padding
/// above and below, as the original draws it.
pub(crate) fn user_rows(out: &mut Vec<Line>, text: &str, width: usize, theme: &Theme) {
    let band = theme.style(Role::BackgroundMessageUser);
    let style = theme.style(Role::Text).patch(band);
    out.push(padded(Vec::new(), width, band));
    for line in wrap::wrap(&[Span::new(text.to_string(), style)], row_width(width)) {
        let mut spans = vec![Span::new(" ", band)];
        spans.extend(line.spans);
        out.push(padded(spans, width, band));
    }
    out.push(padded(Vec::new(), width, band));
    out.push(Line::empty());
}

/// Appends `lines` with the one-cell left padding of a row.
fn indented(out: &mut Vec<Line>, lines: Vec<Line>) {
    for mut line in lines {
        line.spans.insert(0, Span::plain(" "));
        out.push(line);
    }
}

/// A row of `spans` filled to `width` with `fill`, so that a background reaches the edge.
fn padded(mut spans: Vec<Span>, width: usize, fill: Style) -> Line {
    let used: usize = spans.iter().map(Span::width).sum();
    if used < width {
        spans.push(Span::new(" ".repeat(width - used), fill));
    }
    Line::new(spans)
}

/// The Polybius square, the rows of the logo (I and J share a cell, as in the classical one).
pub const SQUARE: [&str; 5] = ["ABCDE", "FGHIK", "LMNOP", "QRSTU", "VWXYZ"];
/// The letters of the name, lit in the square while nothing is generated.
const NAME_LETTERS: &str = "POLYBIUS";
/// Columns of the logo: two of padding, the row number and a space, nine for the square, two
/// of padding.
pub const LOGO_WIDTH: u16 = 15;
/// The logo is drawn when the main column is at least this wide.
pub const LOGO_MIN_INNER: usize = 50;
/// Rows of the logo: the column numbers, the square, the name under it.
const LOGO_ROWS: usize = 7;
/// How many of the newest letters of the stream are lit.
pub const GLOW_LETTERS: usize = 8;

/// What the square shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glow<'a> {
    /// Nothing runs: the letters of the name are lit.
    Idle,
    /// A request is out and no text has come yet: a diagonal sweeps across, one step a frame.
    Waiting(usize),
    /// Text is streaming: the cells of its newest letters are lit, the newest brightest.
    Stream(&'a str),
}

/// The brightness of every cell, 0 (unlit) to 4 (brightest).
pub fn glow_levels(glow: Glow<'_>) -> [[u8; 5]; 5] {
    let mut levels = [[0u8; 5]; 5];
    match glow {
        Glow::Idle => {
            for (row, letters) in SQUARE.iter().enumerate() {
                for (col, letter) in letters.chars().enumerate() {
                    levels[row][col] = u8::from(NAME_LETTERS.contains(letter)) * 3;
                }
            }
        }
        Glow::Waiting(frame) => {
            // Nine diagonals; the front is brightest and leaves a trail of two.
            let front = frame % 9;
            for (row, cells) in levels.iter_mut().enumerate() {
                for (col, level) in cells.iter_mut().enumerate() {
                    *level = match (front + 9 - (row + col)) % 9 {
                        0 => 4,
                        1 => 2,
                        2 => 1,
                        _ => 0,
                    };
                }
            }
        }
        Glow::Stream(text) => {
            let newest = text
                .chars()
                .rev()
                .filter(char::is_ascii_alphabetic)
                .take(GLOW_LETTERS);
            for (age, letter) in newest.enumerate() {
                let letter = match letter.to_ascii_uppercase() {
                    'J' => 'I',
                    other => other,
                };
                let level = match age {
                    0 => 4,
                    1 => 3,
                    2 | 3 => 2,
                    _ => 1,
                };
                for (row, letters) in SQUARE.iter().enumerate() {
                    if let Some(col) = letters.find(letter) {
                        levels[row][col] = levels[row][col].max(level);
                    }
                }
            }
        }
    }
    levels
}

/// What the square shows, and whether the letters come from thinking text: the name while
/// idle, the letters the loop has fed it while a reply streams, the sweep while the request
/// is out and no letter has come (or the text has no Latin letters).
pub fn glow_of<'a>(chat: &Conversation, ui: &'a Ui) -> (Glow<'a>, bool) {
    let Some(reply) = chat.active_reply() else {
        return (Glow::Idle, false);
    };
    let thinking = reply.awaiting_text();
    match ui.glow.as_deref().filter(|letters| !letters.is_empty()) {
        Some(letters) => (Glow::Stream(letters), thinking),
        None => (Glow::Waiting(ui.spinner), thinking),
    }
}

/// A colour between `from` (at 0) and `to` (at 1).
fn mix(from: Color, to: Color, share: f32) -> Color {
    match (from.to_rgb(), to.to_rgb()) {
        (Some(a), Some(b)) => {
            let channel =
                |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * share).round() as u8;
            Color::rgb(channel(a.0, b.0), channel(a.1, b.1), channel(a.2, b.2))
        }
        _ => to,
    }
}

/// The logo of the command bar, at the bottom of `rows` rows: the Polybius square with its
/// row and column numbers, over the name. While a reply streams the square is the generation
/// animation: every generated letter lights its cell (answer text in the accent colour,
/// thinking text in the secondary colour), and the row and column number of the newest
/// letter light up with it, which is that letter's Polybius code.
fn logo(frame: &Frame<'_>, rows: usize) -> Node {
    let theme = frame.theme;
    let (glow, thinking) = glow_of(frame.chat, frame.ui);
    let lit = if thinking {
        theme.style(Role::Secondary)
    } else {
        theme.style(Role::Accent)
    };
    let background = theme.style(Role::Background).bg;
    let muted = theme.style(Role::TextMuted);
    let style_of = |level: u8| match level {
        0 => theme.style(Role::BorderSubtle),
        1 => Style::new().fg(mix(background, lit.fg, 0.45)),
        2 => lit,
        3 => lit.bold(),
        _ => theme.style(Role::Text).bold(),
    };
    let levels = glow_levels(glow);
    // The cell of the newest letter, when a letter is streaming.
    let newest = match glow {
        Glow::Stream(_) => (0..5)
            .flat_map(|row| (0..5).map(move |col| (row, col)))
            .find(|&(row, col)| levels[row][col] == 4),
        Glow::Idle | Glow::Waiting(_) => None,
    };
    let number_style = |hit: bool| if hit { lit.bold() } else { muted };
    let mut lines = vec![Line::empty(); rows.saturating_sub(LOGO_ROWS)];
    let mut header = vec![Span::plain("    ")];
    for col in 0..5 {
        let gap = if col < 4 { " " } else { "" };
        header.push(Span::new(
            format!("{}{gap}", col + 1),
            number_style(newest.is_some_and(|cell| cell.1 == col)),
        ));
    }
    lines.push(Line::new(header));
    for (row, letters) in SQUARE.iter().enumerate() {
        let mut spans = vec![
            Span::plain("  "),
            Span::new(
                format!("{} ", row + 1),
                number_style(newest.is_some_and(|cell| cell.0 == row)),
            ),
        ];
        for (col, letter) in letters.chars().enumerate() {
            let gap = if col + 1 < letters.len() { " " } else { "" };
            spans.push(Span::new(
                format!("{letter}{gap}"),
                style_of(levels[row][col]),
            ));
        }
        lines.push(Line::new(spans));
    }
    let name_style = if glow == Glow::Idle {
        theme.style(Role::Accent).bold()
    } else {
        lit.bold()
    };
    lines.push(Line::new(vec![
        Span::plain("    "),
        Span::new("polybius", name_style),
    ]));
    Node::lines(lines)
}

/// The empty transcript: two quiet lines in the middle of the viewport (the logo, which the
/// original shows here, lives in the command bar).
fn empty_lines(
    chat: &Conversation,
    tools: &[String],
    width: usize,
    viewport: usize,
    theme: &Theme,
) -> Vec<Line> {
    let muted = theme.style(Role::TextMuted);
    let mut block: Vec<Vec<Span>> = Vec::new();
    let subtitle = match (&chat.model, &chat.offline) {
        _ if chat.refusal.is_some() => {
            "no model: the configuration names none this screen can run".to_string()
        }
        (_, Some(_)) => "the model server does not answer".to_string(),
        (Some(model), None) => format!("direct chat with {model}"),
        (None, None) => "asking the server for its model...".to_string(),
    };
    block.push(vec![Span::new(
        wrap::truncate_with_ellipsis(&subtitle, width),
        muted,
    )]);
    let tools = if tools.is_empty() {
        "none".to_string()
    } else {
        tools.join(", ")
    };
    block.push(vec![Span::new(
        wrap::truncate_with_ellipsis(&format!("tools: {tools}; no saved sessions yet"), width),
        muted,
    )]);

    if let (Some(system), Some(label)) = (&chat.system, &chat.system_label) {
        block.push(vec![Span::new(
            wrap::truncate_with_ellipsis(
                &format!(
                    "instructions: {label}, {} characters",
                    system.chars().count()
                ),
                width,
            ),
            muted,
        )]);
    }
    let top = viewport.saturating_sub(block.len()) / 2;
    let mut out = vec![Line::empty(); top];
    for spans in block {
        let used: usize = spans.iter().map(Span::width).sum();
        let left = width.saturating_sub(used) / 2;
        let mut row = vec![Span::plain(" ".repeat(left))];
        row.extend(spans);
        out.push(Line::new(row));
    }
    out
}

/// The commands whose name starts with what is typed, while the editor holds only a command
/// word. Empty when the text is not a command prefix.
pub fn command_suggestions(text: &str) -> Vec<(&'static str, &'static str)> {
    if !text.starts_with('/') || text.contains(char::is_whitespace) {
        return Vec::new();
    }
    COMMANDS
        .iter()
        .copied()
        .filter(|(name, _)| name.starts_with(text) && *name != text)
        .collect()
}

/// How the screen names a mode. The original's labels, except the two the user's word "yolo"
/// would confuse: `guarded` is the user's yolo (every tool call runs, a dangerous command asks
/// once; F5 and `/yolo` toggle it), so it is shown as `yolo`; the original's `yolo` (nothing
/// asks at all) is shown as `Unrestricted`.
pub fn screen_mode_label(mode: CollaborationMode) -> &'static str {
    match mode {
        CollaborationMode::Plan => "Plan",
        CollaborationMode::Build => "Build",
        CollaborationMode::Edit => "Edit",
        CollaborationMode::Guarded => "yolo",
        CollaborationMode::Yolo => "Unrestricted",
        CollaborationMode::Auto => "Auto",
    }
}

/// The mode list's text of a mode: the original's description, with the screen's label in
/// front for the two modes it renames.
fn mode_row_description(mode: CollaborationMode) -> &'static str {
    match mode {
        CollaborationMode::Guarded => {
            "yolo: Full access with single-use confirmation for explicit dangerous commands."
        }
        CollaborationMode::Yolo => "Unrestricted: Edit and run commands with fewer confirmations.",
        other => mode_description(other),
    }
}

/// The `/mode <id>` command of each switchable mode, as the mode list runs it.
const MODE_COMMANDS: [(&str, CollaborationMode); 4] = [
    ("/mode plan", CollaborationMode::Plan),
    ("/mode build", CollaborationMode::Build),
    ("/mode guarded", CollaborationMode::Guarded),
    ("/mode yolo", CollaborationMode::Yolo),
];

/// The modes a `/mode` draft lists (`filterModeOptions` of app-mode-command.ts), as command
/// rows: `/mode <id>` and the mode's description.
pub fn mode_suggestions(text: &str) -> Vec<(&'static str, &'static str)> {
    filter_mode_options(text)
        .iter()
        .filter_map(|option| {
            MODE_COMMANDS
                .iter()
                .find(|(_, mode)| *mode == option.id)
                .map(|(command, mode)| (*command, mode_row_description(*mode)))
        })
        .collect()
}

/// Rows the command panel shows at most, as in the original.
pub const COMMAND_VISIBLE: usize = 6;

/// The narrowest name column of the command panel (the `/` list's).
const COMMAND_NAME_COLUMN: usize = 9;

/// The columns between the longest listed name and its description.
const COMMAND_NAME_GAP: usize = 2;

/// The commands the panel lists for this input and view state, and the index of the selected
/// one among them. Empty when the panel is closed.
pub fn open_suggestions(text: &str, ui: &Ui) -> (Vec<(&'static str, &'static str)>, usize) {
    if ui.command_dismissed {
        return (Vec::new(), 0);
    }
    let all = match mode_command_query(text) {
        Some(_) => mode_suggestions(text),
        None => command_suggestions(text),
    };
    let selected = ui.command_index.min(all.len().saturating_sub(1));
    (all, selected)
}

/// The rows `start..end` the panel shows of `count` commands: at most [`COMMAND_VISIBLE`],
/// moved just far enough to keep the selected row in view.
pub fn command_window(count: usize, selected: usize) -> (usize, usize) {
    let start = selected
        .saturating_sub(COMMAND_VISIBLE - 1)
        .min(count.saturating_sub(COMMAND_VISIBLE));
    (start, (start + COMMAND_VISIBLE).min(count))
}

/// What a key does to the open command panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestAction {
    /// Select this row.
    Select(usize),
    /// Put this command into the input, ready for its argument.
    Fill(&'static str),
    /// Run this command.
    Run(&'static str),
    /// Close the panel.
    Dismiss,
}

/// The keys of the command panel, as in the original: up and down move the selection (it
/// stops at the ends), tab fills the selected command into the input, enter runs it, escape
/// closes the panel. `None` when the panel is closed or the key is not one of these, so
/// that the key keeps its usual meaning.
pub fn suggestion_action(code: KeyCode, mods: Mods, text: &str, ui: &Ui) -> Option<SuggestAction> {
    if !mods.is_empty() {
        return None;
    }
    let (suggestions, selected) = open_suggestions(text, ui);
    let (name, _) = *suggestions.get(selected)?;
    match code {
        KeyCode::Up => Some(SuggestAction::Select(selected.saturating_sub(1))),
        KeyCode::Down => Some(SuggestAction::Select(
            (selected + 1).min(suggestions.len() - 1),
        )),
        KeyCode::Tab => Some(SuggestAction::Fill(name)),
        KeyCode::Enter => Some(SuggestAction::Run(name)),
        KeyCode::Esc => Some(SuggestAction::Dismiss),
        _ => None,
    }
}

fn command_panel(
    suggestions: &[(&str, &str)],
    selected: usize,
    inner: usize,
    theme: &Theme,
    current_mode: Option<CollaborationMode>,
) -> Node {
    let width = inner.saturating_sub(4);
    let (start, end) = command_window(suggestions.len(), selected);
    // The name column: the longest listed name and a gap of two columns (the gap the `/` list
    // has after its longest name, `/memory`, and the original mode panel's
    // `MODE_ROW_DETAIL_GAP_WIDTH`), never narrower than the `/` list's nine columns.
    let name_column = suggestions
        .iter()
        .map(|(name, _)| name.chars().count() + COMMAND_NAME_GAP)
        .max()
        .unwrap_or(0)
        .max(COMMAND_NAME_COLUMN);
    let lines = suggestions[start..end]
        .iter()
        .enumerate()
        .map(|(offset, (name, summary))| {
            let (marker, name_style) = if start + offset == selected {
                ("> ", theme.style(Role::Accent).bold())
            } else {
                ("  ", theme.style(Role::Text))
            };
            let head = format!("{marker}{name:<name_column$}");
            // The mode list marks the session's mode as the original's (`<description>  current`).
            let is_current = current_mode.is_some_and(|mode| {
                MODE_COMMANDS
                    .iter()
                    .any(|(command, listed)| command == name && *listed == mode)
            });
            // The marker stays visible when the description is cut.
            let marker_text = if is_current { "  current" } else { "" };
            let room = width.saturating_sub(head.len() + marker_text.len());
            let rest = format!(
                "{}{marker_text}",
                wrap::truncate_with_ellipsis(summary, room)
            );
            Line::new(vec![
                Span::new(head, name_style),
                Span::new(rest, theme.style(Role::TextMuted)),
            ])
        })
        .collect();
    let title = if current_mode.is_some() {
        " Modes "
    } else {
        " Commands "
    };
    Node::boxed(Border::Rounded, Node::lines(lines).pad_xy(1, 0))
        .title(vec![Span::new(title, theme.style(Role::Border))])
        .border_style(theme.style(Role::Border))
        .fill(theme.style(Role::BackgroundMenu))
}

/// The `/resume` menu in a box `inner` columns wide (the input box's width): the rows of
/// `zc_tui::app_selection_panel::selection_panel` for a content width of `inner - 4`. The prompt
/// and the helper line wrap by words; the list keeps its rows and the two text rows keep their
/// last lines in what is left of the seven (see the module text); an item row is `> ` or two
/// spaces, the name, the room, the detail ending at the right edge (`SelectionRow`); the current
/// session's name is cut to leave room for [`CURRENT_SESSION_MARK`].
fn resume_menu_panel(menu: &ResumeMenu, inner: usize, theme: &Theme) -> Node {
    let content = inner.saturating_sub(4).max(1);
    let view = selection_panel(&menu.state, Some(content), default_tui_copy());
    let room = view.height.saturating_sub(SELECTION_CHROME_ROWS);
    let row_lines = |row: &SelectionPanelRow| -> Vec<Line> {
        match row {
            SelectionPanelRow::Text { fg, text } => wrap::wrap(
                &[Span::new(
                    text.clone(),
                    theme.style(crate::chat_approval::role_of(*fg)),
                )],
                content,
            ),
            SelectionPanelRow::Item {
                key,
                selected,
                disabled,
                fitted,
            } => vec![menu_item_line(
                menu, key, *selected, *disabled, fitted, content, theme,
            )],
        }
    };
    // `selectionContent`: the prompt and the helper line come first, always.
    let (head, list) = view.rows.split_at(view.rows.len().min(2));
    let head: Vec<Line> = head.iter().flat_map(row_lines).collect();
    let list: Vec<Line> = list.iter().flat_map(row_lines).collect();
    let keep = room.saturating_sub(list.len()).min(head.len());
    let mut lines: Vec<Line> = head[head.len() - keep..].to_vec();
    lines.extend(list);
    lines.truncate(room);
    let border = theme.style(crate::chat_approval::role_of(view.border));
    Node::boxed(
        Border::Single,
        Node::lines(lines).wrap(WrapMode::NoWrap).pad(1),
    )
    .title(vec![Span::new(view.title, border)])
    .border_style(border)
    .fill(theme.style(Role::BackgroundPanel))
}

/// One row of the `/resume` menu's list, `content` columns wide (`SelectionRow`: the selector
/// and the name in the accent colour when selected, the name muted when disabled, the detail
/// muted, the room between them at least [`SELECTION_ROW_DETAIL_GAP_WIDTH`]).
fn menu_item_line(
    menu: &ResumeMenu,
    key: &str,
    selected: bool,
    disabled: bool,
    fitted: &FittedSelectionRow,
    content: usize,
    theme: &Theme,
) -> Line {
    let accent = theme.style(Role::Accent);
    let muted = theme.style(Role::TextMuted);
    let name_style = if selected {
        accent
    } else if disabled {
        muted
    } else {
        theme.style(Role::Text)
    };
    let mut spans = vec![Span::new(
        if selected { "> " } else { "  " },
        if selected { accent } else { muted },
    )];
    let mut used = 2;
    if key == menu.current {
        // The name as it would be cut without the mark, less the mark's columns.
        let full = menu
            .state
            .selection
            .items
            .iter()
            .find(|item| item.id == key)
            .map_or(fitted.primary.as_str(), |item| item.primary.as_str());
        let budget = primary_column_budget(fitted.detail_width, content)
            .saturating_sub(display_width(CURRENT_SESSION_MARK))
            .max(1);
        let name = truncate_display(full, budget);
        used += display_width(&name) + display_width(CURRENT_SESSION_MARK);
        spans.push(Span::new(name, name_style));
        spans.push(Span::new(CURRENT_SESSION_MARK, muted));
    } else {
        used += display_width(&fitted.primary);
        spans.push(Span::new(fitted.primary.clone(), name_style));
    }
    if !fitted.detail.is_empty() {
        let gap = content
            .saturating_sub(used + fitted.detail_width)
            .max(SELECTION_ROW_DETAIL_GAP_WIDTH);
        spans.push(Span::new(" ".repeat(gap), muted));
        spans.push(Span::new(fitted.detail.clone(), muted));
    }
    Line::new(spans)
}

/// A panel in place of the input box.
fn bottom_panel(panel: &BottomPanel, inner: usize, theme: &Theme) -> Node {
    let width = inner.saturating_sub(4).max(1);
    let mut lines = Vec::new();
    for row in &panel.rows {
        let mut wrapped = wrap::wrap(&[Span::new(row.text.clone(), theme.style(row.role))], width);
        wrapped.resize_with(usize::from(row.height), Line::empty);
        lines.extend(wrapped);
    }
    let border = theme.style(panel.border);
    Node::boxed(Border::Rounded, Node::lines(lines).pad(1))
        .title(vec![Span::new(format!(" {} ", panel.title), border)])
        .border_style(border)
        .fill(theme.style(Role::BackgroundPanel))
}

/// The rounded input box: the editor, then the model line, on the panel background.
fn input_box(frame: &Frame<'_>, m: &Metrics, editor_rows: u16) -> Node {
    let theme = frame.theme;
    let border = theme.style(Role::BorderActive);
    let model = frame
        .ui
        .selection
        .as_deref()
        .or(frame.chat.model.as_deref())
        .unwrap_or("no model");
    let host = format!(" {}", frame.host);
    let room = m
        .editor
        .saturating_sub(wrap::natural_width(&[Span::plain(host.clone())], 1));
    let model_line = Line::new(vec![
        Span::new(
            wrap::truncate_with_ellipsis(model, room.max(1)),
            theme.style(Role::Text),
        ),
        Span::new(host, theme.style(Role::TextMuted)),
    ]);
    // The box's title is the permission mode, as the original's input pane titles itself
    // (`inputPaneTitle`); the user's yolo toggle (guarded) and the original's yolo carry marked
    // titles that cannot be missed or confused.
    let (title, title_style) = match frame.ui.mode {
        CollaborationMode::Guarded => (
            " YOLO ON: dangerous commands still ask (f5 off) ".to_string(),
            theme.style(Role::Warning).bold(),
        ),
        CollaborationMode::Yolo => (
            " UNRESTRICTED: nothing asks ".to_string(),
            theme.style(Role::Error).bold(),
        ),
        mode => (format!(" {} ", screen_mode_label(mode)), border),
    };
    Node::boxed(
        Border::Rounded,
        Node::column(vec![
            frame
                .composer
                .node(editor_rows, true)
                .height(Size::Fixed(editor_rows)),
            Node::lines(vec![model_line]).height(Size::Fixed(1)),
        ])
        .pad_xy(1, 0),
    )
    .title(vec![Span::new(title, title_style)])
    .border_style(border)
    .fill(theme.style(Role::BackgroundPanel))
    .height(Size::Fixed(editor_rows + 3))
}

/// What the idle status row says, longest first: the longest one that fits is shown.
const IDLE_HINTS: [&str; 4] = [
    "enter send  shift+enter newline  f3 thinking  / commands",
    "enter send  f3 thinking  / commands",
    "/ commands",
    "",
];

/// The row under the input box: spinner and hint on the left, speed and context on the right.
fn status_row(frame: &Frame<'_>, inner: usize) -> Node {
    let theme = frame.theme;
    let muted = theme.style(Role::TextMuted);
    let badge = match frame.chat.active_reply() {
        Some(reply) => live_badge(reply, frame.ui.elapsed_ms, frame.chat.chars_per_token()),
        None => {
            let mut badge = String::new();
            if let Some(reply) = frame.chat.last_answer() {
                badge.push_str(&speeds_label(reply));
            }
            badge.push_str(&context_label(frame.chat));
            badge
        }
    };
    let room = inner.saturating_sub(badge.chars().count() + 3);
    let mut left = vec![Span::plain(" ")];
    let panel_status = frame
        .ui
        .panel
        .as_ref()
        .and_then(|panel| panel.status.as_ref());
    if let Some(status) = panel_status {
        // While the panel is open the keys are its own (Escape denies), so the status row says
        // what it waits for instead of how to interrupt.
        left.push(Span::new(status.clone(), theme.style(Role::Warning)));
    } else if let Some(flash) = &frame.ui.flash {
        left.push(Span::new(flash.clone(), theme.style(Role::Success)));
    } else if let Some(reply) = frame.chat.active_reply() {
        let frame_text = SPINNER_FRAMES[frame.ui.spinner % SPINNER_FRAMES.len()];
        left.push(Span::new(frame_text, theme.style(Role::Accent)));
        left.push(Span::new(" esc to interrupt", muted));
        let what = match reply.running_tool() {
            Some(call) => format!("running {}", call.view.tool_name),
            None => reply_activity(reply).to_string(),
        };
        let elapsed = frame
            .ui
            .elapsed_s
            .map_or_else(String::new, |seconds| format!(" {seconds} s"));
        left.push(Span::new(format!("  {what}{elapsed}"), muted));
    } else if !frame.scroll.at_bottom() {
        left.push(Span::new(
            "scrolled up: ctrl+end returns to the newest row",
            muted,
        ));
    } else {
        let hint = IDLE_HINTS
            .iter()
            .find(|hint| hint.len() <= room)
            .copied()
            .unwrap_or("");
        left.push(Span::new(hint, muted));
    }

    let left_width: usize = left.iter().map(Span::width).sum();
    let badge = wrap::truncate_with_ellipsis(&badge, inner.saturating_sub(left_width + 2));
    let gap = inner.saturating_sub(left_width + badge.chars().count() + 1);
    left.push(Span::plain(" ".repeat(gap)));
    left.push(Span::new(badge, muted));
    Node::lines(vec![Line::new(left)])
}

/// The right side of the status row while a reply streams. Before the first text piece it
/// is the prompt. While nothing has come back: the new tokens estimated from the new text
/// and their running rate over the wait so far. Once the server has spoken: the new tokens
/// it counted (or its own progress, when it reports processing) and the prompt speed. After
/// the first piece: the prompt speed, the tokens generated so far and the generation speed.
///
/// THE COORDINATOR'S DECISION (2026-12-01): under `PROMPT_RATE_MIN_TOKENS` new prompt tokens
/// the time takes the rate's place (`prompt 136 tokens  2.4 s`, after the first piece
/// `prompt 136 new in 2.4 s`): a short prompt's rate is mostly the request's fixed cost.
pub fn live_badge(reply: &Reply, elapsed_ms: Option<u64>, chars_per_token: f64) -> String {
    if reply.pieces == 0 {
        if let Some(work) =
            elapsed_ms.and_then(|elapsed| reply.prompt_live_work(elapsed, chars_per_token))
        {
            return format!(
                "prompt ~{} tokens  {}",
                compact_count(work.tokens),
                work.pace()
            );
        }
        let mut badge = match (reply.progress, reply.prompt_fresh()) {
            (Some(progress), _) if reply.server_processed_prompt() => format!(
                "prompt {}/{}",
                compact_count(progress.processed),
                compact_count(progress.total)
            ),
            (_, Some(fresh)) => format!("prompt {} tokens", compact_count(fresh)),
            _ => return String::new(),
        };
        if let Some(work) = reply.prompt_work() {
            badge.push_str("  ");
            badge.push_str(&work.pace());
        }
        return badge;
    }
    let mut badge = String::new();
    if let Some(work) = reply.prompt_work() {
        badge.push_str(&format!("prompt {}  ", work.value()));
    }
    if let Some((tokens, estimated)) = reply.generated() {
        let mark = if estimated { "~" } else { "" };
        badge.push_str(&format!("{mark}{tokens} tokens  "));
    }
    if let Some(speed) = reply.speed() {
        badge.push_str(&speed.label());
    }
    badge
}

/// The speeds of a finished reply for the status row: `prompt 559.2 tok/s  gen 19.6 tok/s  `
/// (each part only when known, an estimate marked with `~`); a prompt of fewer than
/// `PROMPT_RATE_MIN_TOKENS` new tokens shows its count and time (`prompt 136 new in 2.4 s`).
pub fn speeds_label(reply: &Reply) -> String {
    let mut label = String::new();
    if let Some(work) = reply.prompt_work() {
        label.push_str(&format!("prompt {}  ", work.value()));
    }
    if let Some(speed) = reply.speed() {
        label.push_str(&format!("gen {}  ", speed.label()));
    }
    label
}

/// The context size as the original badge prints it: `12.3K`, or `12.3K (5%)` when the
/// window is known. Empty before the first reply.
pub fn context_label(chat: &Conversation) -> String {
    let Some(tokens) = chat.context_tokens() else {
        return String::new();
    };
    match chat.context_window() {
        Some(window) => format!(
            "{} ({}%)",
            compact_count(tokens),
            (tokens as f64 * 100.0 / window as f64).round()
        ),
        None => compact_count(tokens),
    }
}

/// The sidebar's `compact` value (R27): the setting and its threshold in tokens, `95%
/// (194.6K)`, or `off`.
pub fn auto_compact_value(chat: &Conversation) -> String {
    let label = crate::chat_compact::auto_compact_label(chat.auto_compact_setting());
    match chat.auto_compact_threshold() {
        Some(threshold) => format!("{label} ({})", compact_count(threshold)),
        None => label,
    }
}

/// What a streaming reply is doing: thinking, running a tool, waiting for the model's first
/// text of the current step, or answering.
pub fn reply_activity(reply: &Reply) -> &'static str {
    if reply.is_thinking() {
        "thinking"
    } else if reply.running_tool().is_some() {
        "running"
    } else if reply.awaiting_text() {
        "waiting"
    } else {
        "answering"
    }
}

/// The state word of the sidebar and its colour.
pub fn status_word(chat: &Conversation) -> (&'static str, Role) {
    if chat.offline.is_some() {
        ("offline", Role::Error)
    } else if let Some(reply) = chat.active_reply() {
        let word = if reply.running_tool().is_some() {
            "running tool"
        } else {
            reply_activity(reply)
        };
        (word, Role::Accent)
    } else if chat.refusal.is_some() {
        ("no model", Role::Error)
    } else if chat.model.is_none() {
        ("connecting", Role::Warning)
    } else {
        ("ready", Role::Success)
    }
}

/// The sidebar: product line, session facts, the last reply's measurements, the keys.
fn sidebar(frame: &Frame<'_>) -> Node {
    Node::lines(sidebar_lines(frame).0)
        .pad(1)
        .fill(frame.theme.style(Role::BackgroundElement))
}

/// The sidebar's rows, and the click target of every clickable one (by row index).
fn sidebar_lines(frame: &Frame<'_>) -> (Vec<Line>, Vec<(usize, ClickTarget)>) {
    let mut targets = Vec::new();
    let theme = frame.theme;
    let chat = frame.chat;
    let width = usize::from(SIDEBAR_WIDTH) - 2;
    let muted = theme.style(Role::TextMuted);
    let text = theme.style(Role::Text);
    let accent = theme.style(Role::Accent);
    let row = |label: &str, value: String, style: Style| {
        let label = format!("{label:<13}");
        let value = wrap::truncate_with_ellipsis(&value, width.saturating_sub(label.len()));
        Line::new(vec![Span::new(label, muted), Span::new(value, style)])
    };
    let section = |title: &str| Line::plain(title.to_string(), accent);

    let version = env!("CARGO_PKG_VERSION");
    let mut lines = vec![
        Line::new(vec![
            Span::new("polybius", accent.bold()),
            Span::new(
                format!("{:>w$}", version, w = width.saturating_sub(8)),
                muted,
            ),
        ]),
        Line::plain("direct chat", muted),
        Line::empty(),
        section("Session"),
        row(
            "model",
            frame
                .ui
                .selection
                .clone()
                .or_else(|| chat.model.clone())
                .unwrap_or_else(|| "-".to_string()),
            text,
        ),
        row("endpoint", frame.host.to_string(), text),
    ];
    let (word, role) = status_word(chat);
    lines.push(row("status", word.to_string(), theme.style(role)));
    lines.push(row(
        "mode",
        screen_mode_label(frame.ui.mode).to_string(),
        theme.style(Role::Warning),
    ));
    lines.push(row("memory", frame.ui.memory.clone(), text));
    let prompts = chat
        .items
        .iter()
        .filter(|item| matches!(item, Item::User(_)))
        .count();
    lines.push(row("prompts", prompts.to_string(), text));
    let context = context_label(chat);
    lines.push(row(
        "context",
        if context.is_empty() {
            "-".to_string()
        } else {
            context
        },
        text,
    ));
    lines.push(row(
        "window",
        chat.context_window().map_or_else(
            || "-".to_string(),
            |window| format!("{} tokens", compact_count(window)),
        ),
        text,
    ));
    // R27: the automatic compaction setting and its threshold (`95% (194.6K)`, `off`).
    lines.push(row("compact", auto_compact_value(chat), text));
    // The instruction file travels as the user's default instructions beside ZCodium's system
    // prompt; a custom system prompt replaces the prompt's body instead. BRIEF-22 step 0: the
    // `instructions` line names every file a turn sends: the home file, then the original's
    // files (sent with a custom system prompt too, on their own line under `system`).
    let mut files = Vec::new();
    if let (Some(system), Some(label)) = (&chat.system, &chat.system_label) {
        files.push(InstructionFile {
            label: label.clone(),
            chars: system.chars().count() as u64,
        });
    }
    files.extend(frame.ui.instruction_files.iter().cloned());
    let value_width = width.saturating_sub(13);
    if let (Some(system), None) = (&chat.system, &chat.system_label) {
        lines.push(row("system", system.clone(), text));
        if !files.is_empty() {
            lines.push(row(
                "instructions",
                instructions_value(&files, value_width),
                text,
            ));
        }
    } else {
        lines.push(row(
            "instructions",
            instructions_value(&files, value_width),
            text,
        ));
    }

    // The original's todo section (`todoLines` under a `SidebarSectionHeader`): the progress,
    // then the first six todos of the last TodoWrite with their markers and colours.
    let copy = default_tui_copy();
    lines.push(Line::empty());
    lines.push(Line::plain(
        format!("\u{25bc} {}", copy.sidebar.sections.todos),
        text.bold(),
    ));
    for line in todo_lines(&chat.todos, copy) {
        let role = match line.tone {
            SidebarTone::Text => Role::Text,
            SidebarTone::Muted => Role::TextMuted,
            SidebarTone::Accent => Role::Accent,
        };
        lines.push(Line::plain(
            wrap::truncate_with_ellipsis(&line.text, width),
            theme.style(role),
        ));
    }

    // The original's subagent section (app-sidebar-subagents.tsx), once the Agent tool has
    // started a child: the running count in the header, two rows per running child (its
    // description, then its type and status), the ended ones folded under `Ended (n)`; a click
    // on that row lists them above it (`\u{25bc} Ended (n)`), a click on either row of a child
    // opens its view, whose child is marked `\u{203a}` in the accent colour (BRIEF-19).
    if let Some(runtime) = &frame.ui.runtime_subagents {
        // Lane t18 run 15: on the runtime path the section is the port's own.
        if let Some(section) = &runtime.section {
            lines.push(Line::empty());
            lines.push(Line::plain(
                section.header.text.clone(),
                theme.style(palette_role(section.header.fg)).bold(),
            ));
            for row in section.list.iter().flat_map(|list| &list.rows) {
                if let Some(click) = &row.click {
                    targets.push((lines.len(), ClickTarget::RuntimeSection(click.clone())));
                }
                lines.push(Line::plain(
                    wrap::truncate_with_ellipsis(&row.text, width),
                    theme.style(palette_role(row.fg)),
                ));
            }
        }
    } else if !chat.subagents.is_empty() {
        let labels = &copy.sidebar.subagents;
        let order = subagent_order(chat);
        let running = order
            .iter()
            .filter(|row| row.status == SubagentRowStatus::Running)
            .count();
        let ended = order.len() - running;
        let unfolded = frame.ui.subagents_ended_open;
        let selected = frame.ui.child_view.as_ref().map(|view| &view.agent_id);
        lines.push(Line::empty());
        lines.push(Line::plain(
            format!("\u{25bc} {} ({running})", labels.title),
            text.bold(),
        ));
        for row in order
            .iter()
            .take(if unfolded { order.len() } else { running })
        {
            let chosen = selected == Some(&row.agent_id);
            let target = ClickTarget::Subagent(row.agent_id.clone());
            targets.push((lines.len(), target.clone()));
            lines.push(Line::plain(
                wrap::truncate_with_ellipsis(
                    &format!(
                        "{} {}",
                        if chosen { "\u{203a}" } else { "\u{b7}" },
                        row.description
                    ),
                    width,
                ),
                if chosen { accent } else { text },
            ));
            targets.push((lines.len(), target));
            lines.push(Line::plain(
                wrap::truncate_with_ellipsis(
                    &format!(
                        "  {} \u{b7} {}",
                        row.agent_type,
                        subagent_status_label(row.status)
                    ),
                    width,
                ),
                if row.status == SubagentRowStatus::Failed {
                    theme.style(Role::Error)
                } else {
                    muted
                },
            ));
        }
        if ended > 0 {
            targets.push((lines.len(), ClickTarget::EndedToggle));
            lines.push(Line::plain(
                format!(
                    "{} {}",
                    if unfolded { "\u{25bc}" } else { "\u{25b6}" },
                    (labels.ended)(i64::try_from(ended).unwrap_or(i64::MAX))
                ),
                muted,
            ));
        }
    }

    // R26 item 6: the original's MCP section (app-sidebar-mcp.tsx), after the subagents as
    // there: the summary row, then the servers with their status colour.
    if !frame.ui.mcp.is_empty() {
        lines.push(Line::empty());
        lines.push(Line::plain(
            format!("\u{25bc} {}", copy.sidebar.sections.mcp),
            text.bold(),
        ));
        for line in &frame.ui.mcp {
            let role = match line.tone {
                McpTone::Text => Role::Text,
                McpTone::Muted => Role::TextMuted,
                McpTone::Success => Role::Success,
                McpTone::Accent => Role::Accent,
                McpTone::Danger => Role::Error,
                McpTone::Warning => Role::Warning,
            };
            lines.push(Line::plain(
                wrap::truncate_with_ellipsis(&line.text, width),
                theme.style(role),
            ));
        }
    }

    lines.push(Line::empty());
    lines.push(section("Reply"));
    let last = chat.items.iter().rev().find_map(|item| match item {
        Item::Reply(reply) => Some(reply.as_ref()),
        _ => None,
    });
    let time = |value: Option<u64>| value.map_or_else(|| "-".to_string(), seconds);
    let dash = || "-".to_string();
    lines.push(row(
        "prompt",
        last.and_then(Reply::prompt_total)
            .map_or_else(dash, |total| {
                let cached = last
                    .and_then(|r| r.progress)
                    .map_or(0, |progress| progress.cache);
                if cached > 0 && last.is_some_and(Reply::server_processed_prompt) {
                    format!(
                        "{} tokens, {} cached",
                        compact_count(total),
                        compact_count(cached)
                    )
                } else if let Some(fresh) =
                    last.and_then(Reply::prompt_fresh).filter(|n| *n < total)
                {
                    format!(
                        "{} new of {} tokens",
                        compact_count(fresh),
                        compact_count(total)
                    )
                } else {
                    format!("{} tokens", compact_count(total))
                }
            }),
        text,
    ));
    lines.push(row(
        "prompt speed",
        last.and_then(|reply| {
            frame
                .ui
                .elapsed_ms
                .filter(|_| reply.phase == Phase::Streaming)
                .and_then(|elapsed| reply.prompt_live_work(elapsed, chat.chars_per_token()))
                .or_else(|| reply.prompt_work())
        })
        // `564.7 tok/s`, or under 512 new tokens `136 new in 2.4 s` (the coordinator's decision).
        .map_or_else(dash, |work| work.value()),
        text,
    ));
    lines.push(row(
        "first token",
        time(last.and_then(|r| r.first_ms)),
        text,
    ));
    lines.push(row(
        "first answer",
        time(last.and_then(|r| r.answer_ms)),
        text,
    ));
    lines.push(row("total", time(last.and_then(|r| r.total_ms)), text));
    lines.push(row(
        "tokens",
        last.and_then(Reply::generated)
            .map_or_else(dash, |(tokens, estimated)| {
                format!("{}{tokens}", if estimated { "~" } else { "" })
            }),
        text,
    ));
    lines.push(row(
        "speed",
        last.and_then(Reply::speed)
            .map_or_else(dash, |speed| speed.label()),
        text,
    ));
    lines.push(row(
        "draft",
        last.and_then(|r| r.timings)
            .and_then(|timings| timings.draft)
            .map_or_else(dash, |(proposed, accepted)| {
                format!("{accepted} of {proposed} accepted")
            }),
        text,
    ));
    lines.push(row(
        "finish",
        last.and_then(|r| r.finish.clone())
            .unwrap_or_else(|| "-".to_string()),
        text,
    ));

    lines.push(Line::empty());
    lines.push(section("Keys"));
    let mouse = if frame.ui.mouse_scroll {
        "mouse: wheel scrolls"
    } else {
        "mouse: select text"
    };
    let thinking = if frame.ui.show_reasoning {
        "thinking: shown"
    } else {
        "thinking: folded"
    };
    let yolo = if frame.ui.mode == CollaborationMode::Guarded {
        "yolo: ON"
    } else {
        "yolo: off"
    };
    for (key, what) in [
        ("enter", "send"),
        ("shift+enter", "newline (or ctrl+j)"),
        ("esc", "interrupt"),
        ("pgup pgdn", "scroll"),
        ("f2", mouse),
        ("f3", thinking),
        ("f4", "sidebar"),
        ("f5", yolo),
        ("shift+tab", "permission mode"),
        ("ctrl+c", "quit"),
    ] {
        lines.push(row(key, what.to_string(), text));
    }
    (lines, targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_client::{Delta, ModelInfo, NetEvent, Progress, Timings, TurnEnd};
    use zc_term::grid::Grid;
    use zc_term::layout::layout;
    use zc_term::node::Rect;
    use zc_term::paint::paint;

    fn piece(chat: &mut Conversation, turn: u64, millis: u64, delta: Delta) {
        chat.apply(NetEvent::Delta {
            turn,
            millis,
            delta,
        });
    }

    fn sample() -> Conversation {
        let mut chat = Conversation::new(None, None);
        chat.apply(NetEvent::Models(Ok(vec![ModelInfo {
            id: "test-model".to_string(),
            llama_cpp: true,
            context_window: Some(8000),
        }])));
        let (turn, _) = chat.begin_turn("What is a Polybius square?", &[]);
        for (millis, delta) in [
            (
                100,
                Delta::Reasoning("The user asks about a cipher.".to_string()),
            ),
            (
                900,
                Delta::Text("A **5x5 grid** of letters.\n\n- rows\n- columns\n".to_string()),
            ),
            (
                1900,
                Delta::Usage {
                    prompt_tokens: 1200,
                    completion_tokens: 90,
                },
            ),
            (1900, Delta::Finish("stop".to_string())),
        ] {
            piece(&mut chat, turn, millis, delta);
        }
        chat.apply(NetEvent::Ended {
            turn,
            millis: 1900,
            end: TurnEnd::Complete,
        });
        chat
    }

    fn render(chat: &Conversation, ui: &Ui, cols: u16, rows: u16) -> Vec<String> {
        let theme = Theme::dark();
        let composer = TextArea::new().with_placeholder("Type a prompt");
        let scroll = ScrollState::following();
        let frame = Frame {
            chat,
            composer: &composer,
            scroll: &scroll,
            theme: &theme,
            ui,
            host: "127.0.0.1:9",
            cols,
            rows,
        };
        let tree = layout(&build(&frame), Rect::from_size(cols, rows));
        let mut grid = Grid::new(cols, rows);
        paint(&tree, &mut grid);
        grid.text_lines()
    }

    fn find<'a>(screen: &'a [String], needle: &str) -> &'a str {
        screen
            .iter()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no row contains {needle:?} in:\n{}", screen.join("\n")))
    }

    #[test]
    fn a_panel_takes_the_place_of_the_input_box() {
        let row = |text: &str, role, height| PanelRow {
            text: text.to_string(),
            role,
            height,
        };
        let mut panel = BottomPanel {
            title: "Approval required: Write".to_string(),
            border: Role::Warning,
            rows: vec![
                row("Allow once", Role::Accent, 1),
                row(
                    "a reason long enough to need a second row of this narrow box",
                    Role::Text,
                    2,
                ),
                row("Deny", Role::Text, 1),
            ],
            status: None,
        };
        assert_eq!(panel.height(), 8);
        let ui = Ui {
            panel: Some(panel.clone()),
            ..Ui::default()
        };
        let screen = render(&sample(), &ui, 80, 30);
        let top = screen
            .iter()
            .position(|line| line.contains("Approval required: Write"))
            .expect("the title row");
        assert!(screen[top].contains('\u{256d}'));
        // One row of padding, then the rows in their heights, one row of padding, the border.
        assert!(!screen[top + 1].contains("Allow once"));
        assert!(screen[top + 2].contains("Allow once"));
        // 60 columns of text in 59: the last word goes to the second row.
        assert!(screen[top + 3].contains("a reason long enough"));
        assert!(screen[top + 3].contains("narrow"));
        assert!(screen[top + 4].contains("box") && !screen[top + 4].contains("narrow"));
        assert!(screen[top + 5].contains("Deny"));
        assert!(screen[top + 7].contains('\u{2570}'));
        assert!(!screen.iter().any(|line| line.contains(" Input ")));
        // The status row stays under the panel (at 80 columns the prompt's count and time leave
        // no room for the `/ commands` hint).
        assert!(
            screen[28].contains("gen 50.0 tok/s") && screen[28].trim_end().ends_with("polybius"),
            "{}",
            screen[28]
        );
        panel.status = Some("Approval required for Write.".to_string());
        let ui = Ui {
            panel: Some(panel),
            ..Ui::default()
        };
        let screen = render(&sample(), &ui, 80, 30);
        assert!(
            screen[28].contains("Approval required for Write."),
            "{}",
            screen[28]
        );
    }

    /// Prompts sent while a turn runs stand in the original's queue panel between the
    /// transcript and the input box (texts pinned by lanes/t3/queue_probe.ts): the title with
    /// the count, the hint, numbered rows, `+ n more queued`, one row of margin, then the box.
    /// The hint says what this screen does (submitted when the turn ends), not the original's
    /// `Submitted after the next tool call.`.
    #[test]
    fn queued_prompts_stand_in_the_queue_panel_over_the_input_box() {
        let ui = Ui {
            queued: vec!["second prompt".to_string()],
            ..Ui::default()
        };
        let screen = render(&sample(), &ui, 80, 30);
        let top = screen
            .iter()
            .position(|line| line.contains(" Queue (1) "))
            .unwrap_or_else(|| panic!("the queue panel: {screen:#?}"));
        assert!(screen[top].contains('\u{256d}'));
        assert!(screen[top + 1].contains("Submitted when the current turn ends."));
        assert!(screen[top + 2].contains("1.  second prompt"));
        assert!(screen[top + 3].contains('\u{2570}'));
        assert!(screen[top + 4].trim().is_empty() || !screen[top + 4].contains('\u{2502}'));
        assert!(
            screen[top + 5].contains('\u{256d}'),
            "the input box under the margin"
        );
        let five = Ui {
            queued: (1..=5).map(|n| format!("prompt {n}")).collect(),
            ..Ui::default()
        };
        let screen = render(&sample(), &five, 80, 30);
        let top = screen
            .iter()
            .position(|line| line.contains(" Queue (5) "))
            .expect("the title counts all five");
        assert!(screen[top + 3].contains("2.  prompt 2"));
        assert!(screen[top + 4].contains("3.  prompt 3"));
        assert!(screen[top + 5].contains("+ 2 more queued"));
        assert!(!screen.iter().any(|line| line.contains("prompt 4")));
        // The status row stays the last row of the bar.
        assert!(
            screen[28].contains("gen 50.0 tok/s") && screen[28].trim_end().ends_with("polybius"),
            "{}",
            screen[28]
        );
        // Without a queue, no panel.
        let screen = render(&sample(), &Ui::default(), 80, 30);
        assert!(!screen.iter().any(|line| line.contains("Queue (")));
    }

    #[test]
    fn widths_follow_the_original_shell_and_leave_room_for_the_square() {
        assert_eq!(
            metrics(80, true),
            Metrics {
                sidebar: false,
                inner: 78,
                text: 75,
                logo: true,
                bottom: 63,
                editor: 59
            }
        );
        // 120 columns: sidebar 42 and one column of margin leave 75 inside the shell padding.
        assert_eq!(
            metrics(120, true),
            Metrics {
                sidebar: true,
                inner: 75,
                text: 72,
                logo: true,
                bottom: 60,
                editor: 56
            }
        );
        assert!(!metrics(200, false).sidebar);
        // Too narrow for the square: the input box keeps the whole width.
        let narrow = metrics(40, true);
        assert!(!narrow.logo);
        assert_eq!((narrow.inner, narrow.bottom, narrow.editor), (38, 38, 34));
    }

    #[test]
    fn a_narrow_screen_shows_prompt_answer_command_bar_and_square() {
        let screen = render(&sample(), &Ui::default(), 80, 24);
        assert_eq!(screen.len(), 24);
        assert!(screen.iter().all(|line| line.chars().count() <= 80));
        find(&screen, "What is a Polybius square?");
        find(&screen, "+ Thought");
        assert!(find(&screen, "5x5 grid").contains("A 5x5 grid of letters."));
        // The square sits right of the input box: its first row beside the box's top border,
        // the name beside the status row, which is the last row inside the shell padding.
        // The box is titled with the permission mode, as the original's input pane.
        let top = find(&screen, " Build ");
        assert!(
            top.contains('\u{256d}') && top.trim_end().ends_with("A B C D E"),
            "{top}"
        );
        let model = find(&screen, "test-model");
        assert!(model.contains("test-model 127.0.0.1:9"), "{model}");
        assert!(!model.contains("direct"), "{model}");
        assert!(model.trim_end().ends_with("Q R S T U"), "{model}");
        // 90 tokens over the 1.8 s between the first piece and the end; context 1,290 of 8,000.
        let status = &screen[22];
        // The longest hint that fits beside the badge: since BRIEF-8 2b the badge's prompt part
        // is the estimate's count and time (54 columns in all), which leaves no room for any.
        assert!(
            !status.contains("/ commands") && !status.contains("enter send"),
            "{status}"
        );
        assert!(
            status.contains("prompt ~1200 new in 0.1 s  gen 50.0 tok/s  1.3K (16%)"),
            "{status}"
        );
        assert!(status.trim_end().ends_with("polybius"), "{status}");
        assert!(!screen.iter().any(|line| line.contains("Session")));
        assert!(!screen.iter().any(|line| line.contains("The user asks")));
    }

    #[test]
    fn a_wide_screen_adds_the_sidebar_and_f3_expands_thinking() {
        let ui = Ui {
            show_reasoning: true,
            ..Ui::default()
        };
        let screen = render(&sample(), &ui, 140, 40);
        find(&screen, "- Thought");
        find(&screen, "The user asks about a cipher.");
        assert!(find(&screen, "Session").chars().count() <= 140);
        assert!(find(&screen, "status").contains("ready"));
        assert!(find(&screen, "context ").contains("1.3K (16%)"));
        assert!(find(&screen, "window").contains("8K tokens"));
        assert!(find(&screen, "prompt ").contains("1.2K tokens"));
        assert!(find(&screen, "first token").contains("0.1 s"));
        assert!(find(&screen, "first answer").contains("0.9 s"));
        assert!(find(&screen, "speed   ").contains("50.0 tok/s"));
        assert!(find(&screen, "f3").contains("thinking: shown"));
    }

    #[test]
    fn the_instructions_value_falls_back_from_names_and_size_to_names_to_a_count() {
        let file = |label: &str, chars: u64| InstructionFile {
            label: label.to_string(),
            chars,
        };
        assert_eq!(instructions_value(&[], 27), "none");
        assert_eq!(
            instructions_value(&[file("~/.polybius/AGENTS.md", 1_250)], 27),
            "~/.polybius/AGENTS.md, 1.2K chars"
        );
        let two = [file("~/CLAUDE.md", 900), file("AGENTS.md", 2_000)];
        assert_eq!(
            instructions_value(&two, 40),
            "~/CLAUDE.md, AGENTS.md, 2.9K chars"
        );
        assert_eq!(
            instructions_value(&two, 34),
            "~/CLAUDE.md, AGENTS.md, 2.9K chars"
        );
        assert_eq!(instructions_value(&two, 33), "~/CLAUDE.md, AGENTS.md");
        assert_eq!(instructions_value(&two, 21), "2 files, 2.9K chars");
    }

    #[test]
    fn the_empty_screen_names_the_model_and_keeps_the_square_in_the_bar() {
        let mut chat = Conversation::new(Some("test-model".to_string()), None);
        let screen = render(&chat, &Ui::default(), 100, 30);
        find(&screen, "direct chat with test-model");
        find(&screen, "tools: none; no saved sessions yet");
        assert!(!screen.iter().any(|line| line.contains("instructions:")));
        // Instructions taken from a file are named on the empty screen and in the sidebar, and
        // the offered tools on the empty screen.
        chat.system = Some("x".repeat(14_300));
        chat.system_label = Some("~/CLAUDE.md".to_string());
        let ui = Ui {
            tools: vec!["Read".to_string(), "Write".to_string(), "Edit".to_string()],
            ..Ui::default()
        };
        let wide = render(&chat, &ui, 140, 40);
        find(&wide, "instructions: ~/CLAUDE.md, 14300 characters");
        find(&wide, "tools: Read, Write, Edit; no saved sessions yet");
        assert!(find(&wide, "instructions ").contains("~/CLAUDE.md, 14.3K chars"));
        assert!(!wide.iter().any(|line| line.contains("system prompt")));
        chat.system = None;
        chat.system_label = None;
        assert!(
            find(&screen, "L M N O P")
                .trim_end()
                .ends_with("3 L M N O P")
        );
        // The column numbers stand one row above the square, beside the margin row.
        let numbers = screen
            .iter()
            .position(|line| line.trim_end().ends_with("1 2 3 4 5"))
            .unwrap();
        assert_eq!(numbers, 30 - 1 - 7);
        // The square is in the command bar, not in the middle of the transcript.
        let row = screen
            .iter()
            .position(|line| line.contains("A B C D E"))
            .unwrap();
        assert_eq!(row, 30 - 1 - 6);
        chat.model = None;
        let screen = render(&chat, &Ui::default(), 100, 30);
        find(&screen, "asking the server for its model...");
        chat.apply(NetEvent::Models(Err("cannot reach x".to_string())));
        let screen = render(&chat, &Ui::default(), 100, 30);
        find(&screen, "cannot reach x");
        // No room: the square is left out and the box takes the width.
        let screen = render(&chat, &Ui::default(), 40, 20);
        assert!(!screen.iter().any(|line| line.contains("A B C D E")));
    }

    #[test]
    fn the_status_row_is_live_through_prompt_and_generation() {
        let mut chat = sample();
        let (turn, _) = chat.begin_turn("again", &[]);
        let screen = render(&chat, &Ui::default(), 100, 24);
        let status = find(&screen, "esc to interrupt");
        assert!(status.contains(SPINNER_FRAMES[0]), "{status}");
        assert!(
            status.contains("waiting 0 s") || status.contains("  waiting"),
            "{status}"
        );
        // Prompt processing reported by the server: 2,000 new tokens in 4 s.
        piece(
            &mut chat,
            turn,
            4000,
            Delta::Progress(Progress {
                total: 6000,
                cache: 1000,
                processed: 3000,
                time_ms: 4000,
            }),
        );
        let screen = render(&chat, &Ui::default(), 100, 24);
        let status = find(&screen, "esc to interrupt");
        assert!(status.contains("prompt 3K/6K  500.0 tok/s"), "{status}");
        // Generation: the server's timings arrive with every piece.
        piece(&mut chat, turn, 9000, Delta::Text("Hello".to_string()));
        piece(
            &mut chat,
            turn,
            9000,
            Delta::Timings(Timings {
                prompt_tokens: 5000,
                prompt_speed: 555.5,
                predicted_tokens: 7,
                speed: 24.04,
                draft: Some((10, 6)),
            }),
        );
        let screen = render(&chat, &Ui::default(), 140, 40);
        let status = find(&screen, "esc to interrupt");
        assert!(status.contains("answering"), "{status}");
        assert!(status.contains("7 tokens  24.0 tok/s"), "{status}");
        assert!(find(&screen, "prompt speed").contains("500.0 tok/s"));
        assert!(find(&screen, "prompt ").contains("6K tokens, 1K cached"));
        assert!(find(&screen, "draft").contains("6 of 10 accepted"));
        chat.apply(NetEvent::Ended {
            turn,
            millis: 9500,
            end: TurnEnd::Failed("HTTP 500: boom".to_string()),
        });
        let screen = render(&chat, &Ui::default(), 100, 24);
        find(&screen, "error: HTTP 500: boom");
        assert!(!screen.iter().any(|line| line.contains("esc to interrupt")));
    }

    /// THE COORDINATOR'S DECISION (2026-12-01): under 512 new prompt tokens the sidebar row
    /// `prompt speed` and the status row show the count and the time, from 512 on the rate; the
    /// server's timings stay the source (136 tokens at 136/2.4 tok/s took 2.4 s; 8,848 tokens
    /// at 564.72 tok/s). Without timings, this side's estimate (the new tokens over the wait).
    #[test]
    fn prompt_speed_rows_show_count_and_time_under_512_new_tokens() {
        let finished = |deltas: Vec<(u64, Delta)>| {
            let mut chat = Conversation::new(Some("m".to_string()), None);
            let (turn, _) = chat.begin_turn("hi", &[]);
            for (millis, delta) in deltas {
                piece(&mut chat, turn, millis, delta);
            }
            chat.apply(NetEvent::Ended {
                turn,
                millis: 2600,
                end: TurnEnd::Complete,
            });
            let screen = render(&chat, &Ui::default(), 140, 40);
            (
                find(&screen, "prompt speed").to_string(),
                find(&screen, "prompt ").to_string(),
                screen
                    .iter()
                    .find(|line| line.contains("gen "))
                    .cloned()
                    .unwrap_or_default(),
            )
        };
        let timed = |tokens: u64, speed: f64| {
            finished(vec![
                (2500, Delta::Text("ok".to_string())),
                (
                    2500,
                    Delta::Timings(Timings {
                        prompt_tokens: tokens,
                        prompt_speed: speed,
                        predicted_tokens: 1,
                        speed: 20.0,
                        draft: None,
                    }),
                ),
            ])
        };
        let (side, _, status) = timed(136, 136.0 / 2.4);
        assert!(
            side.trim_end().ends_with("prompt speed 136 new in 2.4 s"),
            "{side}"
        );
        assert!(!side.contains("tok/s"), "{side}");
        assert!(
            status.contains("prompt 136 new in 2.4 s  gen 20.0 tok/s"),
            "{status}"
        );
        let (side, _, status) = timed(8848, 564.72);
        assert!(side.trim_end().ends_with("564.7 tok/s"), "{side}");
        assert!(
            status.contains("prompt 564.7 tok/s  gen 20.0 tok/s"),
            "{status}"
        );
        let (side, _, _) = timed(511, 511.0);
        assert!(side.contains("511 new in 1.0 s"), "{side}");
        let (side, _, _) = timed(512, 512.0);
        assert!(side.contains("512.0 tok/s"), "{side}");
        // No server timings: 59 new tokens until the first event at 1.1 s (an estimate).
        let (side, _, status) = finished(vec![
            (1100, Delta::Text("ok".to_string())),
            (
                1200,
                Delta::Usage {
                    prompt_tokens: 59,
                    completion_tokens: 3,
                },
            ),
        ]);
        assert!(
            side.trim_end().ends_with("prompt speed ~59 new in 1.1 s"),
            "{side}"
        );
        assert!(status.contains("prompt ~59 new in 1.1 s  "), "{status}");
        // BRIEF-8 2b (seen live after reopening a session: `prompt ~5650.6 tok/s`): this side's
        // estimate never shows a rate, above the threshold too. 6,000 tokens count as new (the
        // screen knows no previous request) until the first event at 1.062 s: without server
        // timings, and with timings in which the server processed one token (its cache answered
        // the rest), the rows show the count and the time.
        for processed in [None, Some(1)] {
            let mut deltas = vec![
                (1062, Delta::Text("ok".to_string())),
                (
                    1100,
                    Delta::Usage {
                        prompt_tokens: 6000,
                        completion_tokens: 3,
                    },
                ),
            ];
            if let Some(tokens) = processed {
                deltas.push((
                    1100,
                    Delta::Timings(Timings {
                        prompt_tokens: tokens,
                        prompt_speed: 9400.0,
                        predicted_tokens: 3,
                        speed: 20.0,
                        draft: None,
                    }),
                ));
            }
            let (side, _, status) = finished(deltas);
            assert!(
                side.trim_end().ends_with("prompt speed ~6000 new in 1.1 s"),
                "{processed:?}: {side}"
            );
            assert!(
                status.contains("prompt ~6000 new in 1.1 s  gen "),
                "{processed:?}: {status}"
            );
        }

        // While the server works: its progress (300 new of 400 in 0.6 s) shows the time, 2,000
        // new tokens the rate; the estimate while nothing came back does the same.
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, _) = chat.begin_turn("hi", &[]);
        let progress = |processed, total, time_ms| {
            Delta::Progress(Progress {
                total,
                cache: 0,
                processed,
                time_ms,
            })
        };
        piece(&mut chat, turn, 600, progress(300, 400, 600));
        let reply = chat.active_reply().unwrap();
        assert_eq!(live_badge(reply, None, 3.6), "prompt 300/400  0.6 s");
        piece(&mut chat, turn, 4000, progress(2000, 6000, 4000));
        let reply = chat.active_reply().unwrap();
        assert_eq!(live_badge(reply, None, 3.6), "prompt 2K/6K  500.0 tok/s");
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, _) = chat.begin_turn("hi", &[]);
        chat.apply(NetEvent::StepStarted {
            turn,
            sent_chars: 360,
        });
        let reply = chat.active_reply().unwrap();
        assert_eq!(
            live_badge(reply, Some(1500), 3.6),
            "prompt ~100 tokens  1.5 s"
        );
        chat.apply(NetEvent::StepStarted {
            turn,
            sent_chars: 360 + 3600,
        });
        let reply = chat.active_reply().unwrap();
        assert_eq!(
            live_badge(reply, Some(1500), 3.6),
            // BRIEF-8 2b: an estimate shows no rate, also above the threshold.
            "prompt ~1K tokens  1.5 s"
        );
    }

    #[test]
    fn without_server_timings_the_speed_is_an_estimate_marked_with_a_tilde() {
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, _) = chat.begin_turn("hi", &[]);
        assert_eq!(live_badge(chat.active_reply().unwrap(), None, 3.6), "");
        piece(&mut chat, turn, 1000, Delta::Text("a".to_string()));
        assert_eq!(
            live_badge(chat.active_reply().unwrap(), None, 3.6),
            "~1 tokens  "
        );
        piece(&mut chat, turn, 1100, Delta::Text("b".to_string()));
        piece(&mut chat, turn, 1200, Delta::Text("c".to_string()));
        assert_eq!(
            live_badge(chat.active_reply().unwrap(), None, 3.6),
            "~3 tokens  ~10.0 tok/s"
        );
    }

    #[test]
    fn the_square_shows_the_name_a_sweep_and_the_newest_letters() {
        let lit = |levels: [[u8; 5]; 5]| -> String {
            let mut out = String::new();
            for (row, letters) in SQUARE.iter().enumerate() {
                for (col, letter) in letters.chars().enumerate() {
                    if levels[row][col] > 0 {
                        out.push(letter);
                    }
                }
            }
            out
        };
        assert_eq!(lit(glow_levels(Glow::Idle)), "BILOPSUY");
        // The sweep: the front diagonal at level 4 with a trail of 2 and 1 behind it.
        let sweep = glow_levels(Glow::Waiting(2));
        assert_eq!((sweep[0][2], sweep[1][1], sweep[2][0]), (4, 4, 4));
        assert_eq!((sweep[0][1], sweep[0][0], sweep[0][3]), (2, 1, 0));
        assert_ne!(glow_levels(Glow::Waiting(3)), sweep);
        assert_eq!(glow_levels(Glow::Waiting(11)), sweep);
        // The newest letters of the stream: "jazz" lights Z brightest, then A, then I for J.
        let stream = glow_levels(Glow::Stream("so: jazz"));
        assert_eq!(stream[4][4], 4);
        assert_eq!(stream[0][0], 2);
        assert_eq!(stream[1][3], 2);
        assert_eq!(lit(stream), "AIOSZ");
        assert_ne!(glow_levels(Glow::Stream("so: jazzy")), stream);
        // The loop feeds the letters; without any the square sweeps, and it shows the name
        // again as soon as nothing streams.
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let mut ui = Ui {
            spinner: 5,
            ..Ui::default()
        };
        assert_eq!(glow_of(&chat, &ui), (Glow::Idle, false));
        let (turn, _) = chat.begin_turn("hi", &[]);
        assert_eq!(glow_of(&chat, &ui), (Glow::Waiting(5), true));
        piece(&mut chat, turn, 1, Delta::Reasoning("hmm".to_string()));
        ui.glow = Some("hm".to_string());
        assert_eq!(glow_of(&chat, &ui), (Glow::Stream("hm"), true));
        piece(&mut chat, turn, 2, Delta::Text("ok".to_string()));
        assert_eq!(glow_of(&chat, &ui), (Glow::Stream("hm"), false));
        ui.glow = Some(String::new());
        assert_eq!(glow_of(&chat, &ui), (Glow::Waiting(5), false));
        chat.apply(NetEvent::Ended {
            turn,
            millis: 3,
            end: TurnEnd::Complete,
        });
        assert_eq!(glow_of(&chat, &ui), (Glow::Idle, false));
    }

    #[test]
    fn command_prefixes_are_suggested_until_a_space_or_a_full_name() {
        let names = |text: &str| -> Vec<&str> {
            command_suggestions(text)
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        };
        assert_eq!(
            names("/c"),
            ["/clear", "/copy", "/continue", "/compact", "/compress"]
        );
        assert_eq!(names("/"), COMMANDS.map(|(name, _)| name));
        assert!(names("/clear").is_empty());
        assert!(names("/model x").is_empty());
        assert!(names("hello").is_empty());
    }

    #[test]
    fn user_rows_are_bands_that_reach_the_text_width() {
        let theme = Theme::dark();
        let mut chat = Conversation::new(Some("m".to_string()), None);
        chat.begin_turn("hello there", &[]);
        let lines = transcript_lines(&chat, 30, &theme, &Ui::default());
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|line| line.width() == 30));
        assert_eq!(lines[1].text().trim_end(), " hello there");
        let band = theme.style(Role::BackgroundMessageUser);
        assert!(
            lines
                .iter()
                .all(|line| line.spans.iter().all(|span| span.style.bg == band.bg))
        );
    }

    #[test]
    fn thought_rows_fold_and_unfold_one_by_one_and_all_at_once() {
        let theme = Theme::dark();
        let chat = sample();
        let mut ui = Ui::default();
        let folded = transcript_lines(&chat, 60, &theme, &ui);
        // Band of three rows, a margin row, then the thought row.
        assert_eq!(folded[4].text(), " + Thought");
        assert_eq!(thought_row_at(&chat, 60, &theme, &ui, 4), Some(1));
        assert_eq!(thought_row_at(&chat, 60, &theme, &ui, 3), None);
        ui.toggle(1);
        assert!(ui.expanded(1));
        let open = transcript_lines(&chat, 60, &theme, &ui);
        assert_eq!(open[4].text(), " - Thought");
        assert_eq!(open[5].text(), " The user asks about a cipher.");
        assert_eq!(open.len(), folded.len() + 1);
        ui.toggle(1);
        assert_eq!(transcript_lines(&chat, 60, &theme, &ui), folded);
        ui.toggle(1);
        ui.toggle_all();
        // F3 sets every row to the new setting, including the one flipped on its own.
        assert!(ui.show_reasoning && ui.toggled.is_empty() && ui.expanded(1));
        ui.toggle_all();
        assert_eq!(transcript_lines(&chat, 60, &theme, &ui), folded);
    }

    #[test]
    fn arrows_move_through_the_command_panel_and_tab_enter_escape_act_on_the_selection() {
        let mut ui = Ui::default();
        let act = |code, text: &str, ui: &Ui| suggestion_action(code, Mods::NONE, text, ui);
        // "/" at the start of a message lists every command, the first one selected.
        assert_eq!(open_suggestions("/", &ui).0.len(), COMMANDS.len());
        assert_eq!(
            act(KeyCode::Enter, "/", &ui),
            Some(SuggestAction::Run("/clear"))
        );
        assert_eq!(act(KeyCode::Up, "/", &ui), Some(SuggestAction::Select(0)));
        assert_eq!(act(KeyCode::Down, "/", &ui), Some(SuggestAction::Select(1)));
        ui.command_index = 1;
        assert_eq!(
            act(KeyCode::Tab, "/", &ui),
            Some(SuggestAction::Fill("/model"))
        );
        assert_eq!(act(KeyCode::Down, "/", &ui), Some(SuggestAction::Select(2)));
        // The selection stops at the last row.
        ui.command_index = COMMANDS.len() - 1;
        assert_eq!(
            act(KeyCode::Down, "/", &ui),
            Some(SuggestAction::Select(COMMANDS.len() - 1))
        );
        assert_eq!(
            act(KeyCode::Enter, "/", &ui),
            Some(SuggestAction::Run("/quit"))
        );
        // A narrower list clamps the selection: "/c" lists /clear, /copy, /continue, /compact
        // and /compress.
        assert_eq!(
            act(KeyCode::Tab, "/c", &ui),
            Some(SuggestAction::Fill("/compress"))
        );
        // Other keys, keys with modifiers and inputs that are no command prefix pass through.
        assert_eq!(act(KeyCode::Char('x'), "/", &ui), None);
        assert_eq!(
            suggestion_action(KeyCode::Enter, Mods::SHIFT, "/", &ui),
            None
        );
        assert_eq!(act(KeyCode::Up, "hello", &ui), None);
        assert_eq!(act(KeyCode::Up, "/clear", &ui), None);
        assert_eq!(act(KeyCode::Down, "say /c", &ui), None);
        // Escape closes the panel; after that the keys mean what they usually mean.
        assert_eq!(act(KeyCode::Esc, "/", &ui), Some(SuggestAction::Dismiss));
        ui.command_dismissed = true;
        assert_eq!(act(KeyCode::Down, "/", &ui), None);
    }

    #[test]
    fn the_command_panel_marks_the_selected_row_and_scrolls_to_keep_it_in_view() {
        assert_eq!(command_window(7, 0), (0, 6));
        assert_eq!(command_window(7, 5), (0, 6));
        assert_eq!(command_window(7, 6), (1, 7));
        assert_eq!(command_window(2, 1), (0, 2));
        let theme = Theme::dark();
        let chat = Conversation::new(Some("m".to_string()), None);
        let scroll = ScrollState::following();
        let composer = TextArea::with_text("/");
        let screen_for = |index: usize| {
            let ui = Ui {
                command_index: index,
                ..Ui::default()
            };
            let frame = Frame {
                chat: &chat,
                composer: &composer,
                scroll: &scroll,
                theme: &theme,
                ui: &ui,
                host: "h",
                cols: 100,
                rows: 30,
            };
            let tree = layout(&build(&frame), Rect::from_size(100, 30));
            let mut grid = Grid::new(100, 30);
            paint(&tree, &mut grid);
            grid.text_lines()
        };
        let first = screen_for(0);
        assert!(find(&first, "/clear").contains("> /clear"));
        assert!(find(&first, "/model").contains("  /model"));
        // Six rows are shown: the seventh and eighth commands are below the window.
        assert!(!first.iter().any(|line| line.contains("/quit")));
        let fifth = screen_for(4);
        assert!(find(&fifth, "/system").contains("> /system"));
        assert!(find(&fifth, "/clear").contains("  /clear"));
        let last = screen_for(COMMANDS.len() - 1);
        assert!(find(&last, "/quit").contains("> /quit"));
        assert!(!last.iter().any(|line| line.contains("/clear")));
    }

    /// `/mode` lists the four modes with the original's descriptions, marks the current one, and
    /// the input box and the sidebar name the mode.
    #[test]
    fn the_mode_list_the_input_title_and_the_sidebar_show_the_mode() {
        let theme = Theme::dark();
        let chat = Conversation::new(Some("m".to_string()), None);
        let scroll = ScrollState::following();
        let ui = Ui {
            mode: CollaborationMode::Guarded,
            ..Ui::default()
        };
        let draw_at = |composer: &TextArea, cols: u16| {
            let frame = Frame {
                chat: &chat,
                composer,
                scroll: &scroll,
                theme: &theme,
                ui: &ui,
                host: "h",
                cols,
                rows: 60,
            };
            let tree = layout(&build(&frame), Rect::from_size(cols, 60));
            let mut grid = Grid::new(cols, 60);
            paint(&tree, &mut grid);
            grid.text_lines()
        };
        let draw = |composer: &TextArea| draw_at(composer, 140);
        // At 110 columns (where the rows ran together): every description starts two columns
        // after the longest mode command, `/mode guarded`; the `/` list's names take fourteen
        // columns (`/permissions` and two spaces), a list without it nine (`/memory` and two).
        let narrow = draw_at(&TextArea::with_text("/mode"), 110);
        for (name, description) in mode_suggestions("/mode") {
            let row = find(&narrow, name);
            let expected = format!("{name:<15}{}", &description[..12]);
            assert!(row.contains(&expected), "{expected:?} in {row:?}");
        }
        assert!(find(&narrow, "/mode guarded").contains("/mode guarded  yolo: Full"));
        let commands = draw_at(&TextArea::with_text("/"), 110);
        let clear = find(&commands, "/clear");
        assert!(
            clear.contains("/clear        start a new session (alias of /new)"),
            "{clear}"
        );
        let memory_list = draw_at(&TextArea::with_text("/mem"), 110);
        let memory = find(&memory_list, "/memory");
        assert!(memory.contains("> /memory  "), "{memory}");
        let listed = draw(&TextArea::with_text("/mode"));
        find(&listed, " Modes ");
        assert!(find(&listed, "/mode plan").contains("> /mode plan"));
        // The original's descriptions, with the screen's names for the two renamed modes.
        let guarded = find(&listed, "/mode guarded");
        assert!(
            guarded.contains("yolo: Full access with single-use"),
            "{guarded}"
        );
        assert!(guarded.contains("  current"), "{guarded}");
        assert!(!find(&listed, "/mode build").contains("current"));
        assert!(find(&listed, "/mode yolo").contains("Unrestricted: Edit and run commands"));
        // Filtered as the original filters (its descriptions and ids).
        assert_eq!(
            mode_suggestions("/mode y"),
            [(
                "/mode yolo",
                "Unrestricted: Edit and run commands with fewer confirmations."
            )]
        );
        // The yolo toggle's marked title in the input box, its key and the mode in the sidebar.
        let idle = draw(&TextArea::new());
        assert!(
            idle.iter().any(|row| row.contains(
                "\u{256d}\u{2500} YOLO ON: dangerous commands still ask (f5 off) \u{2500}"
            )),
            "{}",
            idle.join("\n")
        );
        assert!(find(&idle, "mode  ").contains("yolo"));
        assert!(find(&idle, "f5  ").contains("yolo: ON"));
        assert!(find(&idle, "memory  ").contains("off"));
    }
}
