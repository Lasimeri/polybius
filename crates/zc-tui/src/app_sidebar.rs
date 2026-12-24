//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar.tsx` (390 lines): the sidebar: the
//! product line, the status, the subagents, the MCP servers, the modified files, the todos and
//! the workspace at the bottom; in developer mode also the run, the context and the API calls.
//!
//! The React component becomes [`SidebarView`]: the blocks from top to bottom, each with its rows
//! and their colours. A section with an id folds when its header is clicked (`onToggleSection`).
//! The state the subagents section keeps for itself comes in with [`SidebarSubagents`].
//!
//! The chat screen of `polybius` draws its own sidebar (`chat_view`) and takes the todo rows from
//! here ([`todo_lines`], with the three colours of [`SidebarTone`]).

use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::todo::{TodoItem, TodoStatus};
use zc_i18n::types::{TuiCopy, TuiSidebarCacheReadWriteInput};
use zc_term::node::Node;
use zc_term::widgets::scroll::ScrollState;

use crate::app_components::{cells, cut_text_node};
use crate::app_locale::default_tui_copy;
use crate::app_model::{CacheStats, ContextUsage, McpSidebarState, SidebarState};
use crate::app_model_ref::model_display_parts;
use crate::app_sidebar_api::api_section;
use crate::app_sidebar_layout::{
    DEFAULT_SIDEBAR_STATE, SIDEBAR_CONTENT_WIDTH, SIDEBAR_HORIZONTAL_PADDING_COLUMNS,
    SIDEBAR_WIDTH, SidebarSectionExpansion, SidebarSectionId,
};
use crate::app_sidebar_mcp::mcp_section;
use crate::app_sidebar_modified_files::{
    ModifiedFilesSectionView, modified_files_section, modified_files_section_node,
};
use crate::app_sidebar_section_header::{
    SidebarSectionHeader, section_node, sidebar_section_header,
};
use crate::app_sidebar_subagents::{
    SubagentsSectionView, subagents_section, subagents_section_node,
};
use crate::app_subagents::Subagents;
use crate::app_terminal_width::{display_width, truncate_display};
use crate::state::format_number;
use crate::theme::PaletteColor;
use crate::theme::legacy_palette::background;

/// The label column of a sidebar row.
pub const SIDEBAR_LABEL_WIDTH: usize = 9;
/// The value column of a sidebar row.
pub const SIDEBAR_ROW_VALUE_WIDTH: usize = SIDEBAR_CONTENT_WIDTH - SIDEBAR_LABEL_WIDTH - 1;
/// The text of a todo after its marker.
pub const SIDEBAR_TODO_CONTENT_WIDTH: usize = SIDEBAR_CONTENT_WIDTH - 4;
/// Todos shown before the `+N more` row.
pub const SIDEBAR_TODO_LIMIT: usize = 6;

/// `PRODUCT_NAME`.
pub const PRODUCT_NAME: &str = "ZCode";
/// `DEFAULT_PRODUCT_VERSION`.
const DEFAULT_PRODUCT_VERSION: &str = "0.0.0";
/// The status details shown at most.
const STATUS_DETAIL_LIMIT: usize = 2;

/// One text row of the sidebar (`textLine`): one screen row, cut at the sidebar's edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarRow {
    /// The text.
    pub text: String,
    /// The colour.
    pub fg: PaletteColor,
    /// The React key.
    pub key: String,
}

/// A section of plain rows (`sidebarSection`, `McpSection`, `ApiSection`), one empty row above.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarSectionView {
    /// What a click on the header folds; `None` for a section that does not fold.
    pub section: Option<SidebarSectionId>,
    /// The header.
    pub header: SidebarSectionHeader,
    /// The rows, none while the section is folded.
    pub rows: Vec<SidebarRow>,
}

/// A block of the sidebar below the product line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarBlock {
    /// A section of plain rows.
    Section(SidebarSectionView),
    /// The subagents.
    Subagents(SubagentsSectionView),
    /// The modified files.
    ModifiedFiles(ModifiedFilesSectionView),
}

/// The sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarView {
    /// The product's name, bold in the accent colour, and beside it a space and the version,
    /// muted.
    pub product: (String, String),
    /// The subtitle of developer mode.
    pub subtitle: Option<SidebarRow>,
    /// The blocks, top to bottom.
    pub blocks: Vec<SidebarBlock>,
    /// The workspace, on the last row.
    pub footer: SidebarRow,
}

/// The subagents section's part of [`SidebarProps`].
#[derive(Clone, Copy)]
pub struct SidebarSubagents<'a> {
    /// `subagents`.
    pub controller: &'a Subagents,
    /// The ended ones are shown.
    pub ended_open: bool,
    /// The terminal's rows.
    pub terminal_height: usize,
}

/// `SidebarProps` beside the [`SidebarState`].
#[derive(Clone, Copy, Default)]
pub struct SidebarProps<'a> {
    /// `subagents`.
    pub subagents: Option<SidebarSubagents<'a>>,
    /// `copy` (`None`: the default).
    pub copy: Option<&'a TuiCopy>,
    /// `developerMode`.
    pub developer_mode: bool,
    /// `sectionExpansion` (`None`: every section unfolded).
    pub section_expansion: Option<SidebarSectionExpansion>,
    /// `version`.
    pub version: Option<&'a str>,
}

/// `Sidebar`.
pub fn sidebar(state: &SidebarState, props: &SidebarProps<'_>) -> SidebarView {
    let copy = props.copy.unwrap_or_else(|| default_tui_copy());
    let expansion = props
        .section_expansion
        .unwrap_or(DEFAULT_SIDEBAR_STATE.sections);
    let sections = &copy.sidebar.sections;
    let developer_mode = props.developer_mode;
    let plain =
        |title: &str, rows: Vec<SidebarRow>| SidebarBlock::Section(plain_section(title, rows));

    let mut blocks = vec![plain(sections.status, status_lines(state, copy))];
    if let Some(subagents) = props.subagents {
        blocks.push(SidebarBlock::Subagents(subagents_section(
            subagents.controller,
            copy,
            expansion.subagents,
            subagents.ended_open,
            subagents.terminal_height,
        )));
    }
    if developer_mode {
        blocks.push(plain(sections.run, run_lines(state, copy)));
    }
    let no_status = McpSidebarState::default();
    blocks.push(SidebarBlock::Section(mcp_section(
        copy,
        expansion.mcp,
        state.mcp_status.as_ref().unwrap_or(&no_status),
    )));
    blocks.push(SidebarBlock::ModifiedFiles(modified_files_section(
        copy,
        expansion.modified_files,
        &state.modified_files,
    )));
    if developer_mode {
        blocks.push(plain(sections.context, context_lines(state, copy)));
    }
    blocks.push(SidebarBlock::Section(todo_section(
        &state.todos,
        copy,
        expansion.todos,
    )));
    if developer_mode {
        blocks.push(SidebarBlock::Section(api_section(
            copy,
            expansion.apis,
            &state.network_requests,
            state.usage.as_ref(),
        )));
    }
    let version = props.version.unwrap_or(DEFAULT_PRODUCT_VERSION);
    SidebarView {
        product: (PRODUCT_NAME.to_string(), format!(" {version}")),
        subtitle: developer_mode.then(|| {
            text_row(
                copy.sidebar.shell_subtitle,
                PaletteColor::Muted,
                "developer-subtitle",
            )
        }),
        blocks,
        footer: text_row(
            &workspace_footer_label(state),
            PaletteColor::Muted,
            "footer",
        ),
    }
}

/// `sidebarSection` without `collapse`: the title in the accent colour.
fn plain_section(title: &str, rows: Vec<SidebarRow>) -> SidebarSectionView {
    SidebarSectionView {
        section: None,
        header: SidebarSectionHeader {
            text: title.to_string(),
            fg: PaletteColor::Accent,
            bold: true,
            width: SIDEBAR_CONTENT_WIDTH,
        },
        rows,
    }
}

/// `sidebarSection` of the todos, which folds.
fn todo_section(todos: &[TodoItem], copy: &TuiCopy, expanded: bool) -> SidebarSectionView {
    let rows = if expanded {
        todo_lines(todos, copy)
    } else {
        Vec::new()
    };
    SidebarSectionView {
        section: Some(SidebarSectionId::Todos),
        header: sidebar_section_header(copy.sidebar.sections.todos, expanded),
        rows: rows.into_iter().map(SidebarRow::from).collect(),
    }
}

/// `statusLines`: the status, the last event, two details and the last error.
fn status_lines(state: &SidebarState, copy: &TuiCopy) -> Vec<SidebarRow> {
    let cut = |text: &str| truncate_display(text, SIDEBAR_CONTENT_WIDTH);
    let status_color = if state.busy {
        PaletteColor::Accent
    } else {
        PaletteColor::Text
    };
    let mut lines = vec![
        text_row(&cut(&state.status), status_color, "status"),
        sidebar_row(copy.sidebar.status.last, &state.last_event, "last"),
    ];
    for detail in state.status_details.iter().take(STATUS_DETAIL_LIMIT) {
        let key = format!("detail-{detail}");
        lines.push(text_row(&cut(detail), PaletteColor::Warning, &key));
    }
    if let Some(error) = state
        .last_error
        .as_deref()
        .filter(|error| !error.is_empty())
    {
        lines.push(text_row(&cut(error), PaletteColor::Danger, "error"));
    }
    lines
}

/// `runLines`.
fn run_lines(state: &SidebarState, copy: &TuiCopy) -> Vec<SidebarRow> {
    let labels = &copy.sidebar.run;
    let model = model_display_parts(&state.model);
    let or_none = |value: &Option<String>| value.clone().unwrap_or_else(|| "-".to_string());
    let draft = if state.draft.is_empty() {
        labels.draft_empty.to_string()
    } else {
        (labels.draft_chars)(state.draft.encode_utf16().count() as i64)
    };
    vec![
        sidebar_row(labels.mode, &state.mode, "mode"),
        sidebar_row(labels.provider, &model.provider, "provider"),
        sidebar_row(labels.model, &model.model, "model"),
        sidebar_row(labels.thought, &state.thought_level, "thought"),
        sidebar_row(
            labels.workspace,
            &or_none(&state.workspace_directory),
            "workspace",
        ),
        sidebar_row(labels.turn, &or_none(&state.active_turn_id), "turn"),
        sidebar_row(labels.trace, &or_none(&state.trace_id), "trace"),
        sidebar_row(
            labels.messages,
            &state.message_count.to_string(),
            "messages",
        ),
        sidebar_row(labels.draft, &draft, "draft"),
    ]
}

/// `contextLines`.
fn context_lines(state: &SidebarState, copy: &TuiCopy) -> Vec<SidebarRow> {
    let labels = &copy.sidebar.context;
    let usage = state.usage.as_ref();
    let number = |value: i64| format_number(value as f64);
    let of_usage =
        |text: &dyn Fn(&ModelUsageSummary) -> String| usage.map_or_else(|| "-".to_string(), text);
    let window = state.context_usage.context_window.map(|n| n as f64);
    let tokens = of_usage(&|usage| {
        format!(
            "{} {}",
            number(usage.total_tokens),
            copy.sidebar.cache.total
        )
    });
    let input_output = of_usage(&|usage| {
        format!(
            "{} in / {} out",
            number(usage.input_tokens),
            number(usage.output_tokens)
        )
    });
    let reasoning = of_usage(&|usage| number(usage.reasoning_tokens));
    let cache_stats = state.cache_stats.as_ref();
    vec![
        sidebar_row(labels.window, &format_optional_number(window), "window"),
        sidebar_row(
            labels.used,
            &context_used_label(&state.context_usage),
            "used",
        ),
        sidebar_row(labels.tokens, &tokens, "tokens"),
        sidebar_row(labels.input_output, &input_output, "io"),
        sidebar_row(labels.reason, &reasoning, "reasoning"),
        sidebar_row(
            labels.cache,
            &cache_hit_label(usage, cache_stats, copy),
            "cache",
        ),
        sidebar_row(
            labels.cache_read_write,
            &cache_read_write_label(usage, cache_stats, copy),
            "cache-rw",
        ),
    ]
}

/// `rowLine`: a label and a value in two columns.
pub(crate) fn sidebar_row(label: &str, value: &str, key: &str) -> SidebarRow {
    row_line(label, value, key).into()
}

/// `textLine`.
pub(crate) fn text_row(text: &str, fg: PaletteColor, key: &str) -> SidebarRow {
    SidebarRow {
        text: text.to_string(),
        fg,
        key: key.to_string(),
    }
}

fn context_used_label(context_usage: &ContextUsage) -> String {
    let used = context_usage.context_used.map(|used| used as f64);
    match (used, context_usage.context_window) {
        (Some(used), Some(window)) if window > 0 => format!(
            "{} ({})",
            format_number(used),
            format_percent(used / window as f64)
        ),
        (Some(used), _) => format_number(used),
        (None, _) => "-".to_string(),
    }
}

fn cache_hit_label(
    usage: Option<&ModelUsageSummary>,
    cache_stats: Option<&CacheStats>,
    copy: &TuiCopy,
) -> String {
    let labels = &copy.sidebar.cache;
    if let Some(usage) = usage.filter(|usage| usage.input_tokens > 0) {
        let share = usage.cache_read_tokens as f64 / usage.input_tokens as f64;
        return format!("{} {}", format_percent(share), labels.hit);
    }
    match cache_stats.and_then(|stats| stats.last_cache_hit) {
        Some(true) => labels.last_hit.to_string(),
        Some(false) => labels.last_miss.to_string(),
        None => "-".to_string(),
    }
}

fn cache_read_write_label(
    usage: Option<&ModelUsageSummary>,
    cache_stats: Option<&CacheStats>,
    copy: &TuiCopy,
) -> String {
    let read = usage
        .map(|usage| usage.cache_read_tokens as f64)
        .or_else(|| cache_stats.and_then(|stats| stats.cache_read_tokens));
    let write = usage.map(|usage| usage.cache_write_tokens as f64);
    if read.is_none() && write.is_none() {
        return "-".to_string();
    }
    (copy.sidebar.cache.read_write)(&TuiSidebarCacheReadWriteInput {
        read: &format_optional_number(read),
        write: &format_optional_number(write),
    })
}

fn workspace_footer_label(state: &SidebarState) -> String {
    let workspace = state.workspace_directory.as_deref().unwrap_or("-");
    let branch = state.workspace_git_branch.as_deref();
    let value = match branch.filter(|branch| !branch.is_empty()) {
        Some(branch) => format!("{workspace}:{branch}"),
        None => workspace.to_string(),
    };
    truncate_display(&value, SIDEBAR_CONTENT_WIDTH)
}

fn format_optional_number(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_string(), format_number)
}

fn format_percent(value: f64) -> String {
    if !value.is_finite() {
        return "-".to_string();
    }
    // `Math.round`: halves round up.
    format!("{}%", (value * 100.0 + 0.5).floor())
}

/// The palette colour of a sidebar row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTone {
    /// `palette.text`.
    Text,
    /// `palette.muted`.
    Muted,
    /// `palette.accent`.
    Accent,
}

/// One text row of the sidebar (a `textLine`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarLine {
    /// The text (one screen row; the screen cuts what does not fit).
    pub text: String,
    /// Its colour.
    pub tone: SidebarTone,
    /// The React key.
    pub key: String,
}

impl From<SidebarLine> for SidebarRow {
    fn from(line: SidebarLine) -> SidebarRow {
        SidebarRow {
            text: line.text,
            fg: match line.tone {
                SidebarTone::Text => PaletteColor::Text,
                SidebarTone::Muted => PaletteColor::Muted,
                SidebarTone::Accent => PaletteColor::Accent,
            },
            key: line.key,
        }
    }
}

/// The rows of the todo section (`todoLines`): `Progress  done/all`, then `No todos yet.` or the
/// first six todos (`[x]` done and muted, `[>]` in progress and accented, `[ ]` pending), then
/// `+N more`.
pub fn todo_lines(todos: &[TodoItem], copy: &TuiCopy) -> Vec<SidebarLine> {
    let completed = todos
        .iter()
        .filter(|todo| todo.status == TodoStatus::Completed)
        .count();
    let mut lines = vec![row_line(
        copy.sidebar.todos.progress,
        &format!("{completed}/{}", todos.len()),
        "todo-progress",
    )];
    if todos.is_empty() {
        lines.push(text_line(
            copy.sidebar.todos.empty.to_string(),
            SidebarTone::Muted,
            "todo-empty".to_string(),
        ));
        return lines;
    }
    for (index, todo) in todos.iter().take(SIDEBAR_TODO_LIMIT).enumerate() {
        lines.push(text_line(
            format!(
                "{} {}",
                todo_marker(todo.status),
                truncate_display(&todo.content, SIDEBAR_TODO_CONTENT_WIDTH)
            ),
            todo_color(todo.status),
            format!("todo-{index}-{}", todo.content),
        ));
    }
    if todos.len() > SIDEBAR_TODO_LIMIT {
        lines.push(text_line(
            (copy.sidebar.todos.more)((todos.len() - SIDEBAR_TODO_LIMIT) as i64),
            SidebarTone::Muted,
            "todo-more".to_string(),
        ));
    }
    lines
}

/// A label and a value in two columns (`rowLine`).
pub fn row_line(label: &str, value: &str, key: &str) -> SidebarLine {
    text_line(
        format!(
            "{} {}",
            pad_end_display(label, SIDEBAR_LABEL_WIDTH),
            truncate_display(value, SIDEBAR_ROW_VALUE_WIDTH)
        ),
        SidebarTone::Text,
        key.to_string(),
    )
}

fn text_line(text: String, tone: SidebarTone, key: String) -> SidebarLine {
    SidebarLine { text, tone, key }
}

/// `value` cut to `target_cells` and padded with spaces to that width.
pub(crate) fn pad_end_display(value: &str, target_cells: usize) -> String {
    let visible = truncate_display(value, target_cells);
    let pad = target_cells.saturating_sub(display_width(&visible));
    format!("{visible}{}", " ".repeat(pad))
}

fn todo_marker(status: TodoStatus) -> &'static str {
    match status {
        TodoStatus::Completed => "[x]",
        TodoStatus::InProgress => "[>]",
        TodoStatus::Pending => "[ ]",
    }
}

fn todo_color(status: TodoStatus) -> SidebarTone {
    match status {
        TodoStatus::Completed => SidebarTone::Muted,
        TodoStatus::InProgress => SidebarTone::Accent,
        TodoStatus::Pending => SidebarTone::Text,
    }
}

/// The element tree of the sidebar, as high as the row it stands in. The host keeps
/// `directory_scroll` for the list of the subagents.
pub fn sidebar_node(view: &SidebarView, directory_scroll: &ScrollState) -> Node {
    let row = |row: &SidebarRow| cut_text_node(&row.text, row.fg, false);
    let (name, version) = &view.product;
    let name_width = display_width(PRODUCT_NAME);
    let product = Node::row(vec![
        cut_text_node(name, PaletteColor::Accent, true).w(cells(name_width)),
        cut_text_node(version, PaletteColor::Muted, false)
            .w(cells(SIDEBAR_CONTENT_WIDTH - name_width)),
    ]);
    let mut children = vec![product.h(1).w(cells(SIDEBAR_CONTENT_WIDTH))];
    children.extend(view.subtitle.as_ref().map(row));
    children.extend(view.blocks.iter().map(|block| match block {
        SidebarBlock::Section(view) => {
            section_node(&view.header, view.rows.iter().map(row).collect())
        }
        SidebarBlock::Subagents(view) => subagents_section_node(view, directory_scroll),
        SidebarBlock::ModifiedFiles(view) => modified_files_section_node(view),
    }));
    children.push(Node::column(Vec::new()).flex(1));
    children.push(row(&view.footer));
    Node::column(children)
        .pad(cells(SIDEBAR_HORIZONTAL_PADDING_COLUMNS))
        .w(cells(SIDEBAR_WIDTH))
        .fill(background(PaletteColor::PanelAlt.hex()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app_sidebar_modified_files::tests::modified_files_texts;
    use crate::app_startup::tests::{screen_rows, unequal_rows};
    use serde_json::{Value, json};
    use zc_contracts::tools::todo::TodoPriority;

    /// The rows `label` of lanes/t18/tui_helpers_probe.out.
    pub(crate) fn record(label: &str) -> Vec<Value> {
        let head = format!("{label}\t");
        include_str!("../../../lanes/t18/tui_helpers_probe.out")
            .lines()
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// Text elements as the probe writes them: `[text, colour, attributes]`.
    pub(crate) fn texts<'a>(rows: impl IntoIterator<Item = &'a SidebarRow>) -> Vec<Value> {
        let one = |row: &SidebarRow| json!([row.text, row.fg.hex(), null]);
        rows.into_iter().map(one).collect()
    }

    /// The text elements of a section, its header (bold) first.
    pub(crate) fn section_texts(view: &SidebarSectionView) -> Vec<Value> {
        let mut all = vec![json!([view.header.text, view.header.fg.hex(), 1])];
        all.extend(texts(&view.rows));
        all
    }

    /// The sidebar of a recorded case.
    fn recorded_sidebar(case: &Value) -> SidebarView {
        let mut value = case["state"].clone();
        // The probe leaves out fields nothing shows.
        let servers = value.pointer_mut("/mcpStatus/servers");
        for server in servers.and_then(Value::as_object_mut).into_iter().flatten() {
            server.1["updatedAt"] = json!("");
        }
        if let Some(usage) = value.get_mut("usage") {
            usage["source"] = json!("provider");
        }
        for todo in value["todos"].as_array_mut().unwrap() {
            todo["priority"] = json!("medium");
        }
        let state: SidebarState = serde_json::from_value(value).unwrap();
        let more = &case["more"];
        sidebar(
            &state,
            &SidebarProps {
                subagents: None,
                copy: None,
                developer_mode: more["developerMode"] == json!(true),
                section_expansion: serde_json::from_value(more["sectionExpansion"].clone())
                    .unwrap(),
                version: more["version"].as_str(),
            },
        )
    }

    /// Every row of the `sidebar` lines of lanes/t18/sidebar_frames_probe.out: ten states, on
    /// screens higher and lower than the sidebar needs.
    #[test]
    fn the_sidebar_is_drawn_as_recorded() {
        let (mut seen, mut other) = (0, Vec::new());
        for line in include_str!("../../../lanes/t18/sidebar_frames_probe.out").lines() {
            let Some(line) = line.strip_prefix("sidebar\t") else {
                continue;
            };
            seen += 1;
            let case: Value = serde_json::from_str(line).unwrap();
            let height = u16::try_from(case["height"].as_u64().unwrap()).unwrap();
            let node = sidebar_node(&recorded_sidebar(&case), &ScrollState::new());
            let found = screen_rows(&Node::row(vec![node]), cells(SIDEBAR_WIDTH), height);
            for row in unequal_rows(&found, &case["rows"]) {
                other.push(format!("{} {height}, {row}", case["label"]));
            }
        }
        let count = other.len();
        other.truncate(40);
        assert_eq!((seen, count), (30, 0), "{}", other.join("\n"));
    }

    /// `Sidebar` in eight states: plain, developer mode, everything filled, folded, the cache
    /// and the context without a usage.
    #[test]
    fn the_sidebar_is_the_originals() {
        let cases = record("sidebar");
        assert_eq!(cases.len(), 8);
        for case in cases {
            let label = &case["label"];
            let view = recorded_sidebar(&case);
            let mut all = vec![
                json!([view.product.0, PaletteColor::Accent.hex(), 1]),
                json!([view.product.1, PaletteColor::Muted.hex(), null]),
            ];
            all.extend(texts(&view.subtitle));
            for block in &view.blocks {
                match block {
                    SidebarBlock::Section(section) => all.extend(section_texts(section)),
                    SidebarBlock::ModifiedFiles(files) => all.extend(modified_files_texts(files)),
                    SidebarBlock::Subagents(_) => panic!("no subagents here"),
                }
            }
            all.extend(texts([&view.footer]));
            let expected = case["rows"].as_array().unwrap();
            for (at, (seen, row)) in all.iter().zip(expected).enumerate() {
                assert_eq!(seen, row, "{label}, row {at}");
            }
            assert_eq!(all.len(), expected.len(), "{label}");
        }
    }

    fn todo(content: &str, status: TodoStatus) -> TodoItem {
        TodoItem {
            content: content.to_string(),
            status,
            priority: TodoPriority::Medium,
        }
    }

    /// The copy and the cut the original applies (lanes/t3/block_a_probe.ts, `sidebar` lines).
    #[test]
    fn the_todo_rows_follow_the_original() {
        let copy = default_tui_copy();
        let texts = |todos: &[TodoItem]| -> Vec<(String, SidebarTone)> {
            todo_lines(todos, copy)
                .into_iter()
                .map(|line| (line.text, line.tone))
                .collect()
        };
        assert_eq!(
            texts(&[]),
            [
                ("Progress  0/0".to_string(), SidebarTone::Text),
                ("No todos yet.".to_string(), SidebarTone::Muted)
            ]
        );
        let mut todos = vec![
            todo(
                "Port the question panel and its keys to the Rust screen",
                TodoStatus::InProgress,
            ),
            todo("short", TodoStatus::Completed),
        ];
        for index in 0..5 {
            todos.push(todo(&format!("step {index}"), TodoStatus::Pending));
        }
        let rows = texts(&todos);
        assert_eq!(rows[0].0, "Progress  1/7");
        assert_eq!(
            rows[1],
            (
                "[>] Port the question panel and its k...".to_string(),
                SidebarTone::Accent
            )
        );
        assert_eq!(rows[2], ("[x] short".to_string(), SidebarTone::Muted));
        assert_eq!(rows[3], ("[ ] step 0".to_string(), SidebarTone::Text));
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[7], ("+1 more".to_string(), SidebarTone::Muted));
    }
}
