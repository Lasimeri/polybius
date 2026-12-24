//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-modified-files.tsx` (117 lines): the
//! modified files section of the sidebar: at most six files with the lines added and removed.
//!
//! The React component becomes [`ModifiedFilesSectionView`]; a file's row is three texts of fixed
//! widths ([`ModifiedFileRow`]).

use zc_i18n::types::TuiCopy;
use zc_term::node::Node;

use crate::app_components::{cells, text_node};
use crate::app_modified_files::ModifiedFileStat;
use crate::app_sidebar::{SidebarRow, text_row};
use crate::app_sidebar_layout::SIDEBAR_CONTENT_WIDTH;
use crate::app_sidebar_section_header::{
    SidebarSectionHeader, section_node, sidebar_section_header,
};
use crate::state::{format_number, truncate_plain};
use crate::theme::PaletteColor;

const MODIFIED_FILE_ROW_LIMIT: usize = 6;
/// The width of each of the two counts.
pub const MODIFIED_FILE_COUNT_WIDTH: usize = 7;
/// The width of the path.
pub const MODIFIED_FILE_PATH_WIDTH: usize = SIDEBAR_CONTENT_WIDTH - MODIFIED_FILE_COUNT_WIDTH * 2;

/// A file's row: the path (muted, [`MODIFIED_FILE_PATH_WIDTH`] columns), the lines added (accent)
/// and removed (danger), each right-aligned in [`MODIFIED_FILE_COUNT_WIDTH`] columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifiedFileRow {
    /// The whole path (the element's key).
    pub key: String,
    /// The path, cut.
    pub path: String,
    /// `+<n>`.
    pub additions: String,
    /// `-<n>`.
    pub deletions: String,
}

/// A row of the section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModifiedFilesSectionRow {
    /// A file.
    File(ModifiedFileRow),
    /// `No file changes yet.` or `+N more`.
    Text(SidebarRow),
}

/// The section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifiedFilesSectionView {
    /// The header; a click on it folds the section.
    pub header: SidebarSectionHeader,
    /// The rows, none while the section is folded.
    pub rows: Vec<ModifiedFilesSectionRow>,
}

/// `ModifiedFilesSection`.
pub fn modified_files_section(
    copy: &TuiCopy,
    expanded: bool,
    files: &[ModifiedFileStat],
) -> ModifiedFilesSectionView {
    ModifiedFilesSectionView {
        header: sidebar_section_header(copy.sidebar.sections.modified_files, expanded),
        rows: if expanded {
            modified_file_lines(copy, files)
        } else {
            Vec::new()
        },
    }
}

fn modified_file_lines(copy: &TuiCopy, files: &[ModifiedFileStat]) -> Vec<ModifiedFilesSectionRow> {
    let labels = &copy.sidebar.modified_files;
    let muted = |text: &str, key: &str| {
        ModifiedFilesSectionRow::Text(text_row(text, PaletteColor::Muted, key))
    };
    if files.is_empty() {
        return vec![muted(labels.empty, "empty")];
    }
    let mut lines: Vec<ModifiedFilesSectionRow> = files
        .iter()
        .take(MODIFIED_FILE_ROW_LIMIT)
        .map(|file| ModifiedFilesSectionRow::File(modified_file_line(file)))
        .collect();
    if files.len() > MODIFIED_FILE_ROW_LIMIT {
        let more = (labels.more)((files.len() - MODIFIED_FILE_ROW_LIMIT) as i64);
        lines.push(muted(&more, "more"));
    }
    lines
}

fn modified_file_line(file: &ModifiedFileStat) -> ModifiedFileRow {
    ModifiedFileRow {
        key: file.file_path.clone(),
        path: truncate_plain(&file.file_path, MODIFIED_FILE_PATH_WIDTH),
        additions: count_label("+", file.additions),
        deletions: count_label("-", file.deletions),
    }
}

fn count_label(prefix: &str, value: i64) -> String {
    let label = truncate_plain(
        &format!("{prefix}{}", format_number(value as f64)),
        MODIFIED_FILE_COUNT_WIDTH,
    );
    format!("{label:>MODIFIED_FILE_COUNT_WIDTH$}")
}

/// The element tree of the section.
pub fn modified_files_section_node(view: &ModifiedFilesSectionView) -> Node {
    let rows = view.rows.iter().map(|row| match row {
        ModifiedFilesSectionRow::File(file) => {
            let count = cells(MODIFIED_FILE_COUNT_WIDTH);
            let path = text_node(&file.path, PaletteColor::Muted);
            Node::row(vec![
                path.w(cells(MODIFIED_FILE_PATH_WIDTH)),
                text_node(&file.additions, PaletteColor::Accent).w(count),
                text_node(&file.deletions, PaletteColor::Danger).w(count),
            ])
            .w(cells(SIDEBAR_CONTENT_WIDTH))
        }
        ModifiedFilesSectionRow::Text(row) => text_node(&row.text, row.fg),
    });
    section_node(&view.header, rows.collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_sidebar::tests::{record, texts};
    use serde_json::{Value, json};

    /// The text elements of the section, `[text, colour, attributes]`.
    pub(crate) fn modified_files_texts(view: &ModifiedFilesSectionView) -> Vec<Value> {
        let mut all = vec![json!([view.header.text, view.header.fg.hex(), 1])];
        for row in &view.rows {
            match row {
                ModifiedFilesSectionRow::File(file) => all.extend([
                    json!([file.path, PaletteColor::Muted.hex(), null]),
                    json!([file.additions, PaletteColor::Accent.hex(), null]),
                    json!([file.deletions, PaletteColor::Danger.hex(), null]),
                ]),
                ModifiedFilesSectionRow::Text(row) => all.extend(texts([row])),
            }
        }
        all
    }

    #[test]
    fn the_section_is_the_originals() {
        let cases = record("modifiedFilesSection");
        assert_eq!(cases.len(), 4);
        for case in cases {
            let files: Vec<ModifiedFileStat> =
                serde_json::from_value(case["files"].clone()).unwrap();
            let expanded = case["expanded"] == json!(true);
            let view = modified_files_section(default_tui_copy(), expanded, &files);
            assert_eq!(json!(modified_files_texts(&view)), case["rows"], "{case}");
        }
    }
}
