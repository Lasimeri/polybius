//! Port of `apps/zcode-cli/packages/tui/src/app-startup.tsx`: the screen until the application is
//! there: the logo, the directory, and the text that says it starts.
//!
//! Differences: what the screen shows is a [`TuiStartupScreenView`], its element tree (a column over
//! the whole screen, one cell of padding around it, the logo taking the free height) is made of it
//! by [`tui_startup_screen_node`]; the key handler is
//! [`startup_screen_key`], which gives the exit code `onExit` gets.

use zc_term::node::Node;

use crate::app_empty_transcript::{
    EmptyTranscriptLogoView, empty_transcript_logo, empty_transcript_logo_node,
};
use crate::app_result::locale_tag;
use crate::app_selection_keyboard::TuiKeyEvent;
use crate::theme::PaletteColor;
use crate::theme::legacy_palette::foreground;
use crate::types::TuiOptions;

/// The exit code of Ctrl+C on this screen.
const INTERRUPTED_EXIT_CODE: i32 = 130;

/// A row of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupTextRow {
    /// The text.
    pub text: String,
    /// Its colour.
    pub fg: PaletteColor,
}

/// What the screen draws, top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiStartupScreenView {
    /// The logo, not animated.
    pub logo: EmptyTranscriptLogoView,
    /// The directory (an empty row without one).
    pub workspace_directory: StartupTextRow,
    /// `terminal.starting`.
    pub starting: StartupTextRow,
}

/// `TuiStartupScreen`.
pub fn tui_startup_screen(options: &TuiOptions) -> TuiStartupScreenView {
    let copy = zc_i18n::get_zcode_copy(options.locale.map(locale_tag), None);
    TuiStartupScreenView {
        logo: empty_transcript_logo(None),
        workspace_directory: StartupTextRow {
            text: options.workspace_directory.clone().unwrap_or_default(),
            fg: PaletteColor::Muted,
        },
        starting: StartupTextRow {
            text: copy.tui.terminal.starting.to_string(),
            fg: PaletteColor::Text,
        },
    }
}

/// The element tree of the screen, to be laid out over the whole terminal.
pub fn tui_startup_screen_node(view: &TuiStartupScreenView) -> Node {
    let text = |row: &StartupTextRow| Node::label(row.text.as_str(), foreground(row.fg.hex()));
    Node::column(vec![
        empty_transcript_logo_node(&view.logo),
        text(&view.workspace_directory),
        text(&view.starting),
    ])
    .pad(1)
}

/// A key while the screen is shown: Ctrl+C leaves with the code given, nothing else does anything.
pub fn startup_screen_key(key: &TuiKeyEvent) -> Option<i32> {
    (key.ctrl && key.name == "c").then_some(INTERRUPTED_EXIT_CODE)
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};
    use zc_contracts::config::index::SupportedLocale;
    use zc_term::cell::{Attrs, Color};
    use zc_term::grid::Grid;
    use zc_term::layout::layout_with;
    use zc_term::node::Rect;
    use zc_term::paint::paint;

    use super::*;
    use crate::app_components::VIEW_LAYOUT;
    use crate::app_effort_command::tests::components_record;
    use crate::app_empty_transcript::tests::logo_tree;
    use crate::app_shiki_diff_view::{
        OPENTUI_BOLD_ATTRIBUTE, OPENTUI_ITALIC_ATTRIBUTE, OPENTUI_STRIKETHROUGH_ATTRIBUTE,
        OPENTUI_UNDERLINE_ATTRIBUTE,
    };
    use crate::types::tests::tui_options;

    /// The rows of text `node` gives on a screen of this size, without the blanks at their ends.
    pub(crate) fn screen_rows(node: &Node, width: u16, height: u16) -> Vec<String> {
        let mut grid = Grid::new(width, height);
        let tree = layout_with(node, Rect::from_size(width, height), VIEW_LAYOUT);
        paint(&tree, &mut grid);
        let rows = grid.text_lines();
        rows.iter().map(|row| row.trim_end().to_string()).collect()
    }

    /// The numbers of the rows in which a drawn screen is not the recorded one, each with both.
    pub(crate) fn unequal_rows(found: &[String], recorded: &Value) -> Vec<String> {
        let recorded: Vec<&str> = recorded
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row.as_str().unwrap())
            .collect();
        assert_eq!(found.len(), recorded.len(), "the number of rows");
        let pairs = found.iter().zip(recorded).enumerate();
        pairs
            .filter(|(_, (found, recorded))| found.as_str() != *recorded)
            .map(|(row, (found, recorded))| format!("{row}: {found:?} for {recorded:?}"))
            .collect()
    }

    /// How many rows differ in the thumb of the scroll bar alone, at the end of a row (the original
    /// takes its length from what the box showed before), and the other rows that differ.
    pub(crate) fn unequal_but_thumb(found: &[String], recorded: &Value) -> (usize, Vec<String>) {
        let bare = |row: &str| {
            row.trim_end_matches(['\u{2580}', '\u{2584}', '\u{2588}', ' '])
                .to_string()
        };
        let without: Vec<String> = found.iter().map(|row| bare(row)).collect();
        let rows = recorded.as_array().unwrap().iter();
        let rows: Vec<String> = rows.map(|row| bare(row.as_str().unwrap())).collect();
        let unequal = unequal_rows(&without, &json!(rows));
        let all = unequal_rows(found, recorded).len();
        (all - unequal.len(), unequal)
    }

    /// Compares `node`, laid out over `width` columns, with the recorded colours of the rows (a
    /// list per row of `[columns, colour of the text, of the background, attributes]`): the
    /// background of every cell and whether it is underlined or struck, and the colour, bold and
    /// italic of every cell that is not blank. Gives the number of those and the cells that differ.
    pub(crate) fn unequal_colors(node: &Node, width: u16, rows: &Value) -> (usize, Vec<String>) {
        let rows = rows.as_array().unwrap();
        let mut grid = Grid::new(width, u16::try_from(rows.len()).unwrap());
        let area = Rect::from_size(grid.cols(), grid.rows());
        paint(&layout_with(node, area, VIEW_LAYOUT), &mut grid);
        let (mut letters, mut unequal) = (0, Vec::new());
        for (y, spans) in (0..grid.rows()).zip(rows) {
            let spans = spans.as_array().unwrap().iter();
            let recorded: Vec<&Value> = spans
                .flat_map(|span| std::iter::repeat_n(span, span[0].as_u64().unwrap() as usize))
                .collect();
            assert_eq!(recorded.len(), grid.row(y).len());
            for (x, (cell, span)) in grid.row(y).iter().zip(recorded).enumerate() {
                // Where nothing is painted the original's cell is transparent.
                let color = |color: Color| match color.to_rgb() {
                    Some((red, green, blue)) => json!([red, green, blue, 255]),
                    None => json!([0, 0, 0, 0]),
                };
                let attributes = [
                    (Attrs::BOLD, OPENTUI_BOLD_ATTRIBUTE),
                    (Attrs::ITALIC, OPENTUI_ITALIC_ATTRIBUTE),
                    (Attrs::UNDERLINE, OPENTUI_UNDERLINE_ATTRIBUTE),
                    (Attrs::STRIKE, OPENTUI_STRIKETHROUGH_ATTRIBUTE),
                ];
                let attributes = attributes.iter().fold(0, |bits, (own, recorded)| {
                    bits | if cell.style.attrs.contains(*own) {
                        *recorded
                    } else {
                        0
                    }
                });
                let (blank, lines) = (
                    cell.text() == " ",
                    OPENTUI_UNDERLINE_ATTRIBUTE | OPENTUI_STRIKETHROUGH_ATTRIBUTE,
                );
                let shown = if blank { lines } else { u32::MAX };
                let recorded = span[3].as_u64().unwrap() as u32;
                let mut equal =
                    color(cell.style.bg) == span[2] && attributes & shown == recorded & shown;
                if !blank {
                    letters += 1;
                    equal &= color(cell.style.fg) == span[1];
                }
                if !equal {
                    unequal.push(format!("{y} {x} {cell:?} {span}"));
                }
            }
        }
        (letters, unequal)
    }

    /// What the comparison of drawn screens with recorded stages has found so far.
    #[derive(Default)]
    pub(crate) struct ComparedScreens {
        /// The screens, those with colours, and the letters whose colour was compared.
        pub(crate) counts: (usize, usize, usize),
        /// The rows that differ in the thumb of the scroll bar alone.
        pub(crate) thumbs: usize,
        /// The cells of the scroll bar in such rows whose colours differ: the record has the colours
        /// of the thumb with its past only.
        pub(crate) thumb_cells: usize,
        /// The rows that differ from those without the past of the scroll box (`fresh`).
        pub(crate) bars: usize,
        /// The other rows, and the cells, that differ.
        pub(crate) other: Vec<String>,
    }

    impl ComparedScreens {
        /// Compares `node` over a screen of this size with the rows of a stage, and with its
        /// colours where it has them. `at` names the screen.
        pub(crate) fn compare(&mut self, at: &str, node: &Node, size: (u16, u16), stage: &Value) {
            let found = screen_rows(node, size.0, size.1);
            let (thumbs, mut unequal) = unequal_but_thumb(&found, &stage["rows"]);
            self.thumbs += thumbs;
            let fresh = stage.get("fresh").unwrap_or(&stage["rows"]);
            self.bars += unequal_rows(&found, fresh).len();
            self.counts.0 += 1;
            if stage["colors"].is_array() {
                let (letters, cells) = unequal_colors(node, size.0, &stage["colors"]);
                self.counts.1 += 1;
                self.counts.2 += letters;
                // A row that differs, and not beside its thumb, is in `unequal` already.
                let rows = unequal_rows(&found, &stage["rows"]);
                let bar = |cell: &String| {
                    rows.iter().any(|row| {
                        let row = row.split(':').next().unwrap();
                        cell.starts_with(&format!("{row} {} ", size.0 - 1))
                    })
                };
                let (thumb, cells): (Vec<String>, Vec<String>) = cells.into_iter().partition(bar);
                self.thumb_cells += thumb.len();
                unequal.extend(cells);
            }
            self.other
                .extend(unequal.iter().map(|one| format!("{at}, {one}")));
        }

        /// How many differ besides the thumb, and the first of them in each of the first five
        /// screens with one.
        pub(crate) fn unequal(&self) -> (usize, String) {
            let screen = |one: &str| one.split(", ").next().unwrap().to_string();
            let mut first: Vec<&str> = Vec::new();
            for one in &self.other {
                if first.len() < 5 && !first.iter().any(|seen| screen(seen) == screen(one)) {
                    first.push(one);
                }
            }
            (self.other.len(), first.join("\n"))
        }
    }

    /// Every row of the screens of lanes/t18/startup_frame_probe.out.
    #[test]
    fn the_startup_screen_is_drawn_as_recorded() {
        let record = include_str!("../../../lanes/t18/startup_frame_probe.out");
        let (mut screens, mut rows, mut other) = (0, 0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line.strip_prefix("startup\t").unwrap()).unwrap();
            let mut options = tui_options();
            options.locale = serde_json::from_value(row["locale"].clone()).unwrap();
            options.workspace_directory = row["workspaceDirectory"].as_str().map(str::to_string);
            let size = |name: &str| u16::try_from(row[name].as_u64().unwrap()).unwrap();
            let (width, height) = (size("width"), size("height"));
            let node = tui_startup_screen_node(&tui_startup_screen(&options));
            let found = screen_rows(&node, width, height);
            let unequal = unequal_rows(&found, &row["rows"]);
            if !unequal.is_empty() {
                other.push(format!("{width}x{height}: {unequal:#?}"));
            }
            screens += 1;
            rows += found.len();
        }
        assert_eq!((screens, rows), (23, 444));
        assert!(other.is_empty(), "{}", other.join("\n"));
    }

    /// Four locales (`fa` is none of the supported ones: the type cannot hold it, the original
    /// falls back to the language), each with and without a directory; five keys each.
    #[test]
    fn the_screen_and_its_key_are_as_recorded() {
        let rows = components_record("startup");
        assert_eq!(rows.len(), 8);
        for row in rows {
            let mut options = tui_options();
            options.locale = match row["locale"].as_str() {
                Some("fa") => Some(SupportedLocale::FaIr),
                _ => serde_json::from_value(row["locale"].clone()).ok(),
            };
            options.workspace_directory = row["workspaceDirectory"].as_str().map(str::to_string);
            let view = tui_startup_screen(&options);
            let text = |row: &StartupTextRow, absent: bool| {
                let content: Vec<&str> =
                    (!absent).then_some(row.text.as_str()).into_iter().collect();
                json!(["text", {"style": {"fg": row.fg.hex()}}, content])
            };
            let style = json!({
                "flexDirection": "column", "width": "100%", "height": "100%", "padding": 1
            });
            let no_directory = options.workspace_directory.is_none();
            let children = [
                logo_tree(&view.logo),
                text(&view.workspace_directory, no_directory),
                text(&view.starting, false),
            ];
            assert_eq!(
                json!([["box", {"style": style}, children]]),
                row["tree"],
                "{}",
                row["locale"]
            );
            let mut exits: Vec<i32> = Vec::new();
            let mut after: Vec<usize> = Vec::new();
            for key in row["keys"].as_array().unwrap() {
                exits.extend(startup_screen_key(&TuiKeyEvent {
                    ctrl: key["ctrl"] == Value::Bool(true),
                    shift: key["shift"] == Value::Bool(true),
                    ..TuiKeyEvent::named(key["name"].as_str().unwrap())
                }));
                after.push(exits.len());
            }
            assert_eq!(json!([after, exits]), json!([row["after"], row["exits"]]));
        }
    }
}
