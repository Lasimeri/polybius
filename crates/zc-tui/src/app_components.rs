//! Port of `apps/zcode-cli/packages/tui/src/app-components.tsx`: the frame of the screen, the panel
//! with the slash commands that match the draft, the panel that asks for a login.
//!
//! Differences: the element trees are [`AppShellView`], [`SlashSuggestionPanelView`] and
//! [`LoginRequiredPanelView`]; what every panel's box has in common is said in
//! `app_effort_suggestion_panel`. The content and the sidebar of the shell are the host's.

use zc_i18n::types::TuiCopy;
use zc_term::layout::LayoutOptions;
use zc_term::node::{Align, Border, Edges, Justify, Node};
use zc_term::wrap::{Span, WrapMode};

use crate::app_input::visible_slash_command_window;
use crate::app_model::SlashCommand;
use crate::app_sidebar_layout::{SIDEBAR_OVERLAY_BACKGROUND, SidebarLayout};
use crate::app_terminal_width::{display_width, word_wrapped_line_count};
use crate::theme::PaletteColor;
use crate::theme::legacy_palette::{background, foreground, palette};

const SLASH_COMMAND_VISIBLE_COUNT: i64 = 6;
const SLASH_COMMAND_PANEL_CHROME_ROWS: usize = 2;
const SLASH_COMMAND_FALLBACK_CONTENT_WIDTH: usize = 80;
const MIN_SLASH_COMMAND_CONTENT_WIDTH: f64 = 8.0;
/// `SLASH_COMMAND_SELECTOR_WIDTH`: `> ` or two spaces.
pub const SLASH_COMMAND_SELECTOR_WIDTH: usize = 2;
/// `SLASH_COMMAND_SUMMARY_GAP_WIDTH`: the two spaces between the command and its summary.
pub const SLASH_COMMAND_SUMMARY_GAP_WIDTH: usize = 2;
const APP_SHELL_HORIZONTAL_PADDING_COLUMNS: f64 = 2.0;
const APP_MAIN_MARGIN_RIGHT_COLUMNS: usize = 1;
const PANEL_HORIZONTAL_CHROME_COLUMNS: f64 = 4.0;
/// `APP_MAIN_MIN_WIDTH`.
pub const APP_MAIN_MIN_WIDTH: usize = 40;
const LOGIN_REQUIRED_PANEL_HEIGHT: usize = 5;

/// How the element trees of the views are laid out: by the rules of the original's terminal
/// library.
pub const VIEW_LAYOUT: LayoutOptions = LayoutOptions {
    break_after_marks: true,
    exact_shares: true,
    clear_blanks: true,
    bar_arrows: true,
    whole_titles: true,
    flex_none: true,
    middle_cut: true,
    fixed_tabs: 2,
};

/// Where the shell puts the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppShellSidebar {
    /// Nowhere.
    Hidden,
    /// Beside the content.
    Docked,
    /// Over the content at the right edge, the rest of the screen under this colour (red, green,
    /// blue, alpha).
    Overlay([u8; 4]),
}

/// `AppShell`: a row over the whole screen in `background`; the content is a column with one cell
/// of padding, at least [`APP_MAIN_MIN_WIDTH`] wide, that takes the free width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppShellView {
    /// The free columns between the content and a docked sidebar.
    pub main_margin_right: usize,
    /// The sidebar.
    pub sidebar: AppShellSidebar,
}

/// `AppShell`, with or without a sidebar to show. (Its `onMouseUp` is the host's.)
pub fn app_shell(has_sidebar: bool, layout: &SidebarLayout) -> AppShellView {
    let sidebar = match (has_sidebar && layout.visible, layout.overlay) {
        (false, _) => AppShellSidebar::Hidden,
        (true, false) => AppShellSidebar::Docked,
        (true, true) => AppShellSidebar::Overlay(SIDEBAR_OVERLAY_BACKGROUND),
    };
    AppShellView {
        main_margin_right: if sidebar == AppShellSidebar::Docked {
            APP_MAIN_MARGIN_RIGHT_COLUMNS
        } else {
            0
        },
        sidebar,
    }
}

/// The element tree of the shell around `children`, with `sidebar` beside them when it is docked, or
/// at the right edge over them and over the shade that covers them.
pub fn app_shell_node(view: &AppShellView, children: Vec<Node>, sidebar: Option<Node>) -> Node {
    let main_width = cells(APP_MAIN_MIN_WIDTH);
    let mut main = Node::column(children).pad(1).flex(1).min_width(main_width);
    let mut row = Vec::new();
    match view.sidebar {
        AppShellSidebar::Hidden => row.push(main),
        AppShellSidebar::Docked => {
            let mut beside = Edges::NONE;
            beside.right = cells(view.main_margin_right);
            main = Node::column(vec![main]).padding(beside).flex(1);
            row.push(main.min_width(main_width.saturating_add(beside.right)));
            row.extend(sidebar);
        }
        AppShellSidebar::Overlay(shade) => {
            let shade = Node::custom(move |canvas| canvas.shade(shade));
            let above = Node::row(sidebar.into_iter().collect()).justify(Justify::End);
            row.push(Node::stack(vec![Node::row(vec![main]), shade, above]).flex(1));
        }
    }
    Node::row(row).fill(background(palette().background))
}

/// `text` in `color` on one row, not wrapped; one that is too wide is cut in its middle
/// (`height: 1`, `wrapMode: "none"`, `truncate`).
pub(crate) fn cut_text_node(text: &str, color: PaletteColor, bold: bool) -> Node {
    let style = foreground(color.hex());
    let style = if bold { style.bold() } else { style };
    let node = Node::label(text, style);
    node.wrap(WrapMode::NoWrap).ellipsis(true).h(1)
}

/// `node` with `cells` free rows under it (`marginBottom`), which take no part in what the node
/// gives up when space is short: `min_height` is the node's own.
pub(crate) fn with_margin_below(node: Node, cells: u16, min_height: u16) -> Node {
    let mut below = Edges::NONE;
    below.bottom = cells;
    Node::column(vec![node])
        .padding(below)
        .min_height(min_height.saturating_add(cells))
}

/// `count` as a size of a node.
pub(crate) fn cells(count: usize) -> u16 {
    u16::try_from(count).unwrap_or(u16::MAX)
}

/// `text` in `color`, wrapped by words.
pub(crate) fn text_node(text: &str, color: PaletteColor) -> Node {
    Node::label(text, foreground(color.hex()))
}

/// `text` in `color`, not narrower than it is (`flexShrink: 0`).
pub(crate) fn unshrunk(text: &str, color: PaletteColor) -> Node {
    text_node(text, color).w(cells(display_width(text)))
}

/// The box of a panel over the input box: `rows` under each other in a border on the colour
/// `panel`, `height` rows high with its border, one column of padding left and right,
/// `padding_rows` above and below, and one free row under it (`marginBottom`).
pub(crate) fn panel_node(
    title: &str,
    border: PaletteColor,
    height: usize,
    padding_rows: u16,
    rows: Vec<Node>,
) -> Node {
    let border = foreground(border.hex());
    let panel = Node::boxed(Border::Single, Node::column(rows))
        .title(vec![Span::new(title, border)])
        .border_style(border)
        .fill(background(PaletteColor::Panel.hex()))
        .pad_xy(1, padding_rows)
        .h(cells(height));
    with_margin_below(panel, 1, cells(height)).h(cells(height + 1))
}

/// A row of the slash panel: the selector (accent when selected, else muted), the command (accent
/// when selected, else text), two spaces, and the summary (muted), wrapped by words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashSuggestionRow {
    /// `/name`.
    pub command: String,
    /// The summary.
    pub summary: String,
    /// The row is the highlighted one.
    pub selected: bool,
    /// The rows the wrapped summary takes: with a height of one, a wrapped summary would draw over
    /// the commands below it in a narrow terminal.
    pub height: usize,
}

impl SlashSuggestionRow {
    /// The text before the command.
    pub fn selector(&self) -> &'static str {
        if self.selected { "> " } else { "  " }
    }

    /// The selector's colour.
    pub fn selector_fg(&self) -> PaletteColor {
        if self.selected {
            PaletteColor::Accent
        } else {
            PaletteColor::Muted
        }
    }

    /// The command's colour.
    pub fn command_fg(&self) -> PaletteColor {
        if self.selected {
            PaletteColor::Accent
        } else {
            PaletteColor::Text
        }
    }
}

/// What the slash panel draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashSuggestionPanelView {
    /// The title in the top border.
    pub title: &'static str,
    /// The box's height, its border included.
    pub height: usize,
    /// The rows, top to bottom.
    pub rows: Vec<SlashSuggestionRow>,
}

/// `SlashSuggestionPanel` in a box whose content is `content_width` columns wide (none: 80); none
/// without a command.
pub fn slash_suggestion_panel(
    commands: &[SlashCommand],
    content_width: Option<f64>,
    copy: &TuiCopy,
    selected_index: i64,
) -> Option<SlashSuggestionPanelView> {
    if commands.is_empty() {
        return None;
    }
    let visible =
        visible_slash_command_window(commands, selected_index, SLASH_COMMAND_VISIBLE_COUNT);
    let row_content_width = normalize_slash_command_content_width(content_width);
    let rows: Vec<SlashSuggestionRow> = visible
        .items
        .iter()
        .enumerate()
        .map(|(index, one)| {
            let command = format!("/{}", one.name);
            SlashSuggestionRow {
                height: slash_command_row_height(&command, &one.summary, row_content_width),
                command,
                summary: one.summary.clone(),
                selected: index == visible.selected_index,
            }
        })
        .collect();
    Some(SlashSuggestionPanelView {
        title: copy.slash.title,
        height: SLASH_COMMAND_PANEL_CHROME_ROWS + rows.iter().map(|row| row.height).sum::<usize>(),
        rows,
    })
}

/// The element tree of the slash panel, with the free row under it.
pub fn slash_suggestion_panel_node(view: &SlashSuggestionPanelView) -> Node {
    let gap = " ".repeat(SLASH_COMMAND_SUMMARY_GAP_WIDTH);
    let rows = view.rows.iter().map(|row| {
        Node::row(vec![
            text_node(row.selector(), row.selector_fg()).w(cells(SLASH_COMMAND_SELECTOR_WIDTH)),
            unshrunk(&row.command, row.command_fg()),
            unshrunk(&gap, PaletteColor::Muted),
            text_node(&row.summary, PaletteColor::Muted).min_width(1),
        ])
        .align(Align::Start)
        .h(cells(row.height))
    });
    panel_node(
        view.title,
        PaletteColor::Border,
        view.height,
        0,
        rows.collect(),
    )
}

/// The element tree of the login panel, with the free row under it.
pub fn login_required_panel_node(view: &LoginRequiredPanelView) -> Node {
    let rows = vec![
        text_node(view.message, PaletteColor::Warning),
        text_node(view.help, PaletteColor::Muted),
    ];
    panel_node(view.title, PaletteColor::Warning, view.height, 0, rows)
}

/// `actionPanelContentWidthForTerminal`: the columns inside a panel of the content.
pub fn action_panel_content_width_for_terminal(terminal_width: f64, sidebar_width: usize) -> usize {
    let margin = if sidebar_width > 0 {
        APP_MAIN_MARGIN_RIGHT_COLUMNS
    } else {
        0
    };
    let taken = (sidebar_width + margin) as f64 + APP_SHELL_HORIZONTAL_PADDING_COLUMNS;
    let main_width = (terminal_width.floor() - taken).max(APP_MAIN_MIN_WIDTH as f64);
    normalize_slash_command_content_width(Some(main_width - PANEL_HORIZONTAL_CHROME_COLUMNS))
}

/// What the login panel draws: a box whose border is `warning`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginRequiredPanelView {
    /// The title in the top border.
    pub title: &'static str,
    /// The box's height, its border included.
    pub height: usize,
    /// The first row (in `warning`).
    pub message: &'static str,
    /// The second row (muted).
    pub help: &'static str,
}

/// `LoginRequiredPanel`.
pub fn login_required_panel(copy: &TuiCopy) -> LoginRequiredPanelView {
    LoginRequiredPanelView {
        title: copy.login_required.title,
        height: LOGIN_REQUIRED_PANEL_HEIGHT,
        message: copy.login_required.message,
        help: copy.login_required.help,
    }
}

fn slash_command_row_height(command: &str, summary: &str, row_content_width: usize) -> usize {
    let summary_width = row_content_width
        .saturating_sub(
            SLASH_COMMAND_SELECTOR_WIDTH + display_width(command) + SLASH_COMMAND_SUMMARY_GAP_WIDTH,
        )
        .max(1);
    word_wrapped_line_count(summary, summary_width as f64)
}

fn normalize_slash_command_content_width(content_width: Option<f64>) -> usize {
    match content_width {
        Some(width) if width.is_finite() => {
            width.floor().max(MIN_SLASH_COMMAND_CONTENT_WIDTH) as usize
        }
        _ => SLASH_COMMAND_FALLBACK_CONTENT_WIDTH,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_file_mention_panel::tests::panel_box;
    use crate::app_locale::default_tui_copy;
    use crate::app_model_suggestion_panel::tests::recorded_width;
    use crate::app_startup::tests::{screen_rows, unequal_rows};

    /// The cases of lanes/t18/panel_frames_probe.out of one kind (`panel` or `tree`) and name.
    pub(crate) fn panel_frames(kind: &str, name: &str) -> Vec<Value> {
        let head = format!("{kind}\t");
        let key = if kind == "tree" { "label" } else { "name" };
        include_str!("../../../lanes/t18/panel_frames_probe.out")
            .lines()
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).unwrap())
            .filter(|row: &Value| row[key] == name)
            .collect()
    }

    /// The rows in which `panel`, alone on the recorded screen, is not the recorded one.
    pub(crate) fn unequal_panel_rows(panel: Node, frame: &Value) -> Vec<String> {
        let size = |name: &str| u16::try_from(frame[name].as_u64().unwrap()).unwrap();
        let found = screen_rows(&Node::column(vec![panel]), size("width"), size("height"));
        unequal_rows(&found, &frame["rows"])
    }

    #[test]
    fn the_shell_places_the_sidebar_as_recorded() {
        let rows = components_record("appShell");
        assert_eq!(rows.len(), 8);
        for row in rows {
            let layout = SidebarLayout {
                overlay: row["overlay"].as_bool().unwrap(),
                reserved_width: 0,
                visible: row["visible"].as_bool().unwrap(),
                wide: false,
            };
            let view = app_shell(!row["sidebar"].is_null(), &layout);
            let main = json!({
                "flexDirection": "column", "flexGrow": 1, "height": "100%",
                "marginRight": view.main_margin_right, "minWidth": APP_MAIN_MIN_WIDTH, "padding": 1
            });
            let mut children = vec![json!(["box", {"style": main}, ["MAIN"]])];
            match view.sidebar {
                AppShellSidebar::Hidden => {}
                AppShellSidebar::Docked => children.push(json!("SIDEBAR")),
                AppShellSidebar::Overlay([red, green, blue, alpha]) => {
                    let style = json!({
                        "alignItems": "flex-end",
                        "backgroundColor": ["rgba", red, green, blue, alpha],
                        "bottom": 0, "left": 0, "position": "absolute", "right": 0, "top": 0,
                        "zIndex": 10
                    });
                    children.push(json!(["box", {"style": style}, ["SIDEBAR"]]));
                }
            }
            let style = json!({
                "backgroundColor": PaletteColor::Background.hex(), "flexDirection": "row",
                "height": "100%", "padding": 0, "width": "100%"
            });
            assert_eq!(json!([["box", {"style": style}, children]]), row["tree"]);
        }
    }

    fn row_tree(row: &SlashSuggestionRow) -> Value {
        let muted = PaletteColor::Muted.hex();
        let text = |fg: PaletteColor, width: usize, text: &str| {
            let style = json!({"fg": fg.hex(), "flexShrink": 0, "width": width});
            json!(["text", {"style": style}, [text]])
        };
        let summary = json!({"fg": muted, "flexShrink": 1, "minWidth": 1, "wrapMode": "word"});
        let gap = " ".repeat(SLASH_COMMAND_SUMMARY_GAP_WIDTH);
        let cells = json!([
            text(row.selector_fg(), SLASH_COMMAND_SELECTOR_WIDTH, row.selector()),
            text(row.command_fg(), display_width(&row.command), &row.command),
            ["text", {"style": {"fg": muted, "flexShrink": 0}}, [gap]],
            ["text", {"style": summary}, [row.summary]]
        ]);
        let style = json!({
            "alignItems": "flex-start", "flexDirection": "row", "height": row.height,
            "width": "100%"
        });
        json!(["box", {"style": style}, cells])
    }

    /// How many cases of the components records `draw` gives a panel that is drawn as the
    /// original's renderer drew the case's recorded tree. A difference is a failure.
    pub(crate) fn drawn_trees(name: &str, draw: impl Fn(&Value) -> Option<Node>) -> usize {
        let cases = components_record(name);
        let (mut drawn, mut other) = (0, Vec::new());
        for frame in panel_frames("tree", name) {
            for at in frame["at"].as_array().unwrap() {
                let at = at.as_u64().unwrap() as usize;
                let panel = draw(&cases[at]).expect("a panel");
                drawn += 1;
                for row in unequal_panel_rows(panel, &frame) {
                    other.push(format!("case {at}, {} columns, {row}", frame["width"]));
                }
            }
        }
        let count = other.len();
        other.truncate(30);
        assert!(other.is_empty(), "{count} rows\n{}", other.join("\n"));
        drawn
    }

    fn recorded_slash_view(row: &Value) -> Option<SlashSuggestionPanelView> {
        // The panel does not read `usage`, which the type requires; the record leaves it out.
        let mut commands = row["commands"].clone();
        for one in commands.as_array_mut().unwrap() {
            one["usage"] = json!("");
        }
        let commands: Vec<SlashCommand> = serde_json::from_value(commands).unwrap();
        slash_suggestion_panel(
            &commands,
            recorded_width(&row["contentWidth"]),
            default_tui_copy(),
            row["selectedIndex"].as_i64().unwrap(),
        )
    }

    /// The cases without a command have no panel.
    #[test]
    fn the_slash_and_login_panels_are_drawn_as_recorded() {
        let cases = components_record("slashPanel");
        let shown = cases.iter().filter(|row| row["tree"] != json!([])).count();
        let slash = |row: &Value| Some(slash_suggestion_panel_node(&recorded_slash_view(row)?));
        assert_eq!(drawn_trees("slashPanel", slash), shown);
        let login = |row: &Value| {
            let copy = &zc_i18n::get_zcode_copy(row["locale"].as_str(), None).tui;
            Some(login_required_panel_node(&login_required_panel(copy)))
        };
        assert_eq!(drawn_trees("loginPanel", login), 3);
    }

    #[test]
    fn the_slash_panel_draws_the_recorded_tree() {
        let rows = components_record("slashPanel");
        assert_eq!(rows.len(), 96);
        for row in rows {
            let view = recorded_slash_view(&row);
            let tree = view.map_or(json!([]), |view| {
                let rows: Vec<Value> = view.rows.iter().map(row_tree).collect();
                panel_box(view.title, view.height, &rows)
            });
            let (index, width) = (&row["selectedIndex"], &row["contentWidth"]);
            assert_eq!(tree, row["tree"], "{index} {width}");
        }
    }

    #[test]
    fn the_content_width_and_the_login_panel_are_the_recorded_ones() {
        let rows = components_record("actionWidth");
        assert_eq!(rows.len(), 8);
        for row in rows {
            let found = action_panel_content_width_for_terminal(
                recorded_width(&row["terminal"]).unwrap(),
                row["sidebar"].as_u64().unwrap() as usize,
            );
            assert_eq!(json!(found), row["answer"], "{row}");
        }
        let rows = components_record("loginPanel");
        assert_eq!(rows.len(), 3);
        for row in rows {
            let copy = &zc_i18n::get_zcode_copy(row["locale"].as_str(), None).tui;
            assert_eq!(json!(copy.slash.title), row["slashTitle"]);
            let view = login_required_panel(copy);
            let text =
                |fg: PaletteColor, text: &str| json!(["text", {"style": {"fg": fg.hex()}}, [text]]);
            let texts = [
                text(PaletteColor::Warning, view.message),
                text(PaletteColor::Muted, view.help),
            ];
            let mut tree = panel_box(view.title, view.height, &texts);
            tree[0][1]["style"]["borderColor"] = json!(PaletteColor::Warning.hex());
            assert_eq!(tree, row["tree"]);
        }
    }
}
