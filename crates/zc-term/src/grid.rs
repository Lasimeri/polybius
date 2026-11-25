//! The in-memory screen: a rectangle of [`Cell`]s the program paints into each frame.
//!
//! Invariant kept by every method: a wide cell (`width == 2`) is always directly followed by a
//! continuation cell (`width == 0`), and every continuation cell directly follows a wide cell.
//! Writing over one half of a wide cluster blanks the other half, so a grid can never describe
//! a screen a terminal could not show.
//!
//! The grid also records where the text cursor should be shown after the frame (see
//! [`Grid::set_cursor`]); [`crate::diff`] turns that into cursor moves and show or hide.

use crate::cell::{Cell, Style};
use crate::width::{grapheme_indices, grapheme_width};

/// A `cols` x `rows` array of cells, row-major, origin at the top left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    cols: u16,
    rows: u16,
    cells: Vec<Cell>,
    cursor: Option<(u16, u16)>,
}

impl Grid {
    /// A grid of blank cells with the default style and no cursor.
    pub fn new(cols: u16, rows: u16) -> Grid {
        Grid {
            cols,
            rows,
            cells: vec![Cell::default(); usize::from(cols) * usize::from(rows)],
            cursor: None,
        }
    }

    /// Width in columns.
    pub fn cols(&self) -> u16 {
        self.cols
    }

    /// Height in rows.
    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// `(cols, rows)`.
    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    fn index(&self, x: u16, y: u16) -> usize {
        usize::from(y) * usize::from(self.cols) + usize::from(x)
    }

    /// The cell at column `x`, row `y`, or `None` outside the grid.
    pub fn cell(&self, x: u16, y: u16) -> Option<&Cell> {
        if x < self.cols && y < self.rows {
            self.cells.get(self.index(x, y))
        } else {
            None
        }
    }

    /// One row of cells; empty outside the grid.
    pub fn row(&self, y: u16) -> &[Cell] {
        if y >= self.rows {
            return &[];
        }
        let start = self.index(0, y);
        &self.cells[start..start + usize::from(self.cols)]
    }

    /// The text of row `y` as the terminal would show it: the text of every cell that holds text,
    /// continuation cells skipped, trailing blanks kept.
    pub fn row_text(&self, y: u16) -> String {
        self.row(y).iter().map(Cell::text).collect()
    }

    /// Every row as text with trailing blanks removed.
    pub fn text_lines(&self) -> Vec<String> {
        (0..self.rows)
            .map(|y| self.row_text(y).trim_end_matches(' ').to_string())
            .collect()
    }

    /// Where the text cursor is shown after the frame, or `None` for hidden.
    pub fn cursor(&self) -> Option<(u16, u16)> {
        self.cursor
    }

    /// Sets the cursor position to show after the frame (`None` hides it). A position outside the
    /// grid hides the cursor.
    pub fn set_cursor(&mut self, cursor: Option<(u16, u16)>) {
        self.cursor = cursor.filter(|&(x, y)| x < self.cols && y < self.rows);
    }

    /// Blanks every cell (default style) and hides the cursor.
    pub fn clear(&mut self) {
        for cell in &mut self.cells {
            *cell = Cell::default();
        }
        self.cursor = None;
    }

    /// Changes the size, keeping the content of the overlapping area. New cells are blank. A wide
    /// cluster cut by the new right edge is blanked. A cursor outside the new size is hidden.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        if (cols, rows) == (self.cols, self.rows) {
            return;
        }
        let mut cells = vec![Cell::default(); usize::from(cols) * usize::from(rows)];
        let keep_cols = usize::from(cols.min(self.cols));
        for y in 0..usize::from(rows.min(self.rows)) {
            let source = y * usize::from(self.cols);
            let target = y * usize::from(cols);
            cells[target..target + keep_cols]
                .clone_from_slice(&self.cells[source..source + keep_cols]);
            if keep_cols > 0 && cells[target + keep_cols - 1].is_wide() {
                let style = cells[target + keep_cols - 1].style;
                cells[target + keep_cols - 1] = Cell::blank(style);
            }
        }
        self.cols = cols;
        self.rows = rows;
        self.cells = cells;
        self.cursor = self.cursor.filter(|&(x, y)| x < cols && y < rows);
    }

    /// Blanks the other half of the wide cluster that covers `(x, y)`, if any. Call before
    /// overwriting that cell.
    fn break_pair(&mut self, x: u16, y: u16) {
        let index = self.index(x, y);
        let (width, style) = (self.cells[index].width, self.cells[index].style);
        if width == 0 && x > 0 {
            self.cells[index - 1] = Cell::blank(self.cells[index - 1].style);
        } else if width == 2 && x + 1 < self.cols {
            self.cells[index + 1] = Cell::blank(style);
        }
    }

    /// Writes one cluster of width 1 or 2 whose cells all lie inside the grid.
    fn place(&mut self, x: u16, y: u16, cluster: &str, width: u8, style: Style) {
        self.break_pair(x, y);
        if width == 2 {
            self.break_pair(x + 1, y);
        }
        let index = self.index(x, y);
        self.cells[index] = Cell::new(cluster, style);
        self.cells[index].width = width;
        if width == 2 {
            self.cells[index + 1] = Cell::continuation(style);
        }
    }

    /// Writes `text` starting at `(x, y)`, one grapheme cluster per cell run, and returns the
    /// number of columns written. See [`Grid::put_in`] for the rules.
    pub fn put(&mut self, x: u16, y: u16, text: &str, style: Style) -> usize {
        self.put_in(i32::from(x), i32::from(y), text, style, 0, self.cols)
    }

    /// Writes `text` starting at column `x` (negative: starts left of the screen) of row `y`,
    /// clipped to the columns `min_x..max_x` (also clipped to the grid). Rules:
    ///
    /// - Clusters of width 0 (control characters including `\t` and `\n`, lone combining marks,
    ///   zero-width spaces) are skipped and take no column: expand tabs and split lines first.
    /// - A wide cluster is written as a wide cell plus a continuation cell. A wide cluster that
    ///   would cross either clip edge is not written; at the right edge writing stops there.
    /// - Overwriting half of an existing wide cluster blanks the other half.
    /// - Returns the total width of the clusters written; clusters left of `min_x` and
    ///   everything from the first cluster that does not fit on the right are not counted.
    pub fn put_in(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        style: Style,
        min_x: u16,
        max_x: u16,
    ) -> usize {
        if y < 0 || y >= i32::from(self.rows) {
            return 0;
        }
        let y = y as u16;
        let min_x = i64::from(min_x);
        let max_x = i64::from(max_x.min(self.cols));
        let mut position = i64::from(x);
        let mut written = 0usize;
        for (_, cluster) in grapheme_indices(text) {
            let width = grapheme_width(cluster);
            if width == 0 {
                continue;
            }
            let end = position + width as i64;
            if end > max_x {
                break;
            }
            if position >= min_x {
                self.place(position as u16, y, cluster, width as u8, style);
                written += width;
            }
            position = end;
        }
        written
    }

    /// Fills the rectangle (clipped to the grid) with blanks of the given style.
    pub fn fill(&mut self, x: u16, y: u16, w: u16, h: u16, style: Style) {
        self.fill_with(x, y, w, h, " ", style);
    }

    /// Fills the rectangle (clipped to the grid) with copies of the first grapheme cluster of
    /// `text`. A wide cluster is repeated in pairs; an odd last column gets a blank. A cluster
    /// without width fills with blanks.
    pub fn fill_with(&mut self, x: u16, y: u16, w: u16, h: u16, text: &str, style: Style) {
        if x >= self.cols || y >= self.rows {
            return;
        }
        let end_x = u32::from(x) + u32::from(w);
        let end_x = end_x.min(u32::from(self.cols)) as u16;
        let end_y = (u32::from(y) + u32::from(h)).min(u32::from(self.rows)) as u16;
        let proto = Cell::new(text, style);
        for row in y..end_y {
            let mut column = x;
            while column < end_x {
                if proto.width == 2 && column + 1 < end_x {
                    self.place(column, row, proto.text(), 2, style);
                    column += 2;
                } else {
                    let (cluster, width) = if proto.width == 2 {
                        (" ", 1)
                    } else {
                        (proto.text(), proto.width)
                    };
                    self.place(column, row, cluster, width, style);
                    column += 1;
                }
            }
        }
    }

    /// Lays `style` over the style of every cell of the rectangle (clipped to the grid), with
    /// [`Style::patch`]: the text stays, colours that are not `Default` replace, attributes add.
    pub fn patch_style(&mut self, x: u16, y: u16, w: u16, h: u16, style: Style) {
        if x >= self.cols || y >= self.rows {
            return;
        }
        let end_x = (u32::from(x) + u32::from(w)).min(u32::from(self.cols)) as u16;
        let end_y = (u32::from(y) + u32::from(h)).min(u32::from(self.rows)) as u16;
        for row in y..end_y {
            for column in x..end_x {
                let index = self.index(column, row);
                self.cells[index].style = self.cells[index].style.patch(style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{Attrs, Color};

    const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";

    /// Checks the pairing invariant over the whole grid.
    fn assert_pairs(grid: &Grid) {
        for y in 0..grid.rows() {
            let row = grid.row(y);
            for (x, cell) in row.iter().enumerate() {
                match cell.width {
                    2 => {
                        assert!(x + 1 < row.len(), "wide cell in last column at ({x},{y})");
                        assert_eq!(
                            row[x + 1].width,
                            0,
                            "wide cell without continuation ({x},{y})"
                        );
                    }
                    0 => {
                        assert!(x > 0, "continuation at column 0, row {y}");
                        assert_eq!(row[x - 1].width, 2, "orphan continuation at ({x},{y})");
                    }
                    1 => assert!(!cell.text().is_empty(), "narrow cell without text"),
                    other => panic!("width {other} at ({x},{y})"),
                }
            }
        }
    }

    #[test]
    fn new_grid_is_blank() {
        let grid = Grid::new(4, 2);
        assert_eq!(grid.size(), (4, 2));
        assert_eq!((grid.cols(), grid.rows()), (4, 2));
        assert!(grid.cell(0, 0).is_some_and(Cell::is_blank));
        assert!(grid.cell(3, 1).is_some());
        assert!(grid.cell(4, 0).is_none());
        assert!(grid.cell(0, 2).is_none());
        assert_eq!(grid.row(0).len(), 4);
        assert!(grid.row(2).is_empty());
        assert_eq!(grid.cursor(), None);
        assert_eq!(grid.text_lines(), vec!["", ""]);
        let empty = Grid::new(0, 0);
        assert!(empty.cell(0, 0).is_none());
        assert_eq!(empty.text_lines().len(), 0);
    }

    #[test]
    fn put_writes_text_and_returns_columns() {
        let mut grid = Grid::new(10, 2);
        let style = Style::new().bold();
        assert_eq!(grid.put(2, 1, "abc", style), 3);
        assert_eq!(grid.row_text(1), "  abc     ");
        assert_eq!(grid.cell(2, 1).map(|c| c.style), Some(style));
        assert_eq!(grid.cell(5, 1).map(|c| c.style), Some(Style::DEFAULT));
        assert_eq!(grid.text_lines(), vec!["", "  abc"]);
    }

    #[test]
    fn put_clips_at_the_right_edge_and_outside() {
        let mut grid = Grid::new(5, 1);
        assert_eq!(grid.put(3, 0, "abcdef", Style::DEFAULT), 2);
        assert_eq!(grid.row_text(0), "   ab");
        assert_eq!(grid.put(5, 0, "x", Style::DEFAULT), 0);
        assert_eq!(grid.put(0, 1, "x", Style::DEFAULT), 0);
        assert_eq!(grid.put(9, 0, "x", Style::DEFAULT), 0);
        assert_eq!(grid.row_text(0), "   ab");
    }

    #[test]
    fn put_wide_cluster_makes_a_pair() {
        let mut grid = Grid::new(6, 1);
        assert_eq!(grid.put(1, 0, "\u{6F22}x", Style::DEFAULT), 3);
        assert_eq!(
            grid.cell(1, 0).map(|c| (c.text(), c.width)),
            Some(("\u{6F22}", 2))
        );
        assert_eq!(grid.cell(2, 0).map(|c| (c.text(), c.width)), Some(("", 0)));
        assert_eq!(grid.cell(3, 0).map(Cell::text), Some("x"));
        assert_eq!(grid.row_text(0), " \u{6F22}x  ");
        assert_pairs(&grid);
    }

    #[test]
    fn put_wide_cluster_at_last_column_is_not_written() {
        let mut grid = Grid::new(3, 1);
        assert_eq!(grid.put(2, 0, "\u{6F22}", Style::DEFAULT), 0);
        assert!(grid.cell(2, 0).is_some_and(Cell::is_blank));
        assert_eq!(grid.put(1, 0, "a\u{6F22}", Style::DEFAULT), 1);
        assert_eq!(grid.row_text(0), " a ");
        assert_pairs(&grid);
    }

    #[test]
    fn overwriting_half_of_a_wide_cluster_blanks_the_other_half() {
        let styled = Style::new().bg(Color::Indexed(4));
        let mut grid = Grid::new(6, 1);
        grid.put(1, 0, "\u{6F22}", styled);
        // Overwrite the continuation: the leader becomes a blank with its own style.
        grid.put(2, 0, "z", Style::DEFAULT);
        assert_eq!(grid.row_text(0), "  z   ");
        assert_eq!(grid.cell(1, 0).map(|c| c.style), Some(styled));
        assert_pairs(&grid);
        // Overwrite the leader: the continuation becomes a blank.
        let mut grid = Grid::new(6, 1);
        grid.put(1, 0, "\u{6F22}", Style::DEFAULT);
        grid.put(1, 0, "y", Style::DEFAULT);
        assert_eq!(grid.row_text(0), " y    ");
        assert_pairs(&grid);
        // A wide cluster written over the right half of another and the left half of a third.
        let mut grid = Grid::new(8, 1);
        grid.put(0, 0, "\u{6F22}\u{5B57}", Style::DEFAULT);
        grid.put(1, 0, "\u{3042}", Style::DEFAULT);
        assert_eq!(grid.row_text(0), " \u{3042}     ");
        assert_pairs(&grid);
    }

    #[test]
    fn combining_marks_and_zwj_sequences_stay_in_one_cell() {
        let mut grid = Grid::new(8, 1);
        assert_eq!(grid.put(0, 0, "e\u{0301}x", Style::DEFAULT), 2);
        assert_eq!(grid.cell(0, 0).map(Cell::text), Some("e\u{0301}"));
        assert_eq!(grid.put(2, 0, FAMILY, Style::DEFAULT), 2);
        let family = grid.cell(2, 0).expect("cell exists");
        assert_eq!((family.text(), family.width), (FAMILY, 2));
        assert!(!family.text.is_inline());
        assert_eq!(grid.cell(3, 0).map(|c| c.width), Some(0));
        assert_pairs(&grid);
    }

    #[test]
    fn control_and_zero_width_clusters_are_skipped() {
        let mut grid = Grid::new(8, 1);
        assert_eq!(
            grid.put(0, 0, "a\tb\nc\u{1b}[d\u{200B}e", Style::DEFAULT),
            6
        );
        assert_eq!(grid.row_text(0), "abc[de  ");
        for cell in grid.row(0) {
            assert!(!cell.text().contains(|c: char| c.is_control()));
        }
    }

    #[test]
    fn put_in_clips_left_and_right() {
        let mut grid = Grid::new(10, 1);
        // Text starts 2 columns left of the screen: "ab" is clipped away.
        assert_eq!(grid.put_in(-2, 0, "abcdef", Style::DEFAULT, 0, 10), 4);
        assert_eq!(grid.row_text(0), "cdef      ");
        // Clip window 3..6.
        let mut grid = Grid::new(10, 1);
        assert_eq!(grid.put_in(1, 0, "abcdefgh", Style::DEFAULT, 3, 6), 3);
        assert_eq!(grid.row_text(0), "   cde    ");
        // A wide cluster straddling the left clip edge is dropped, one straddling the right edge
        // stops the write.
        let mut grid = Grid::new(10, 1);
        assert_eq!(
            grid.put_in(2, 0, "\u{6F22}\u{5B57}\u{3042}", Style::DEFAULT, 3, 7),
            2
        );
        assert_eq!(grid.row_text(0), "    \u{5B57}    ");
        assert_pairs(&grid);
        // Negative row.
        assert_eq!(grid.put_in(0, -1, "x", Style::DEFAULT, 0, 10), 0);
        // max_x beyond the grid is clipped to the grid.
        let mut grid = Grid::new(3, 1);
        assert_eq!(grid.put_in(0, 0, "abcdef", Style::DEFAULT, 0, 99), 3);
    }

    #[test]
    fn extreme_coordinates_and_empty_grids_do_not_panic() {
        let mut grid = Grid::new(5, 2);
        assert_eq!(grid.put_in(i32::MAX, 0, "abc", Style::DEFAULT, 0, 5), 0);
        assert_eq!(grid.put_in(i32::MIN, 0, "abc", Style::DEFAULT, 0, 5), 0);
        assert_eq!(grid.put_in(0, i32::MAX, "abc", Style::DEFAULT, 0, 5), 0);
        assert_eq!(grid.put_in(0, 0, "abc", Style::DEFAULT, 4, 2), 0);
        assert_eq!(grid.put(u16::MAX, u16::MAX, "abc", Style::DEFAULT), 0);
        assert_eq!(grid.text_lines(), vec!["", ""]);
        for (cols, rows) in [(0, 0), (0, 3), (3, 0)] {
            let mut empty = Grid::new(cols, rows);
            assert_eq!(empty.put(0, 0, "abc", Style::DEFAULT), 0);
            empty.fill(0, 0, 9, 9, Style::new().bold());
            empty.patch_style(0, 0, 9, 9, Style::new().bold());
            empty.set_cursor(Some((0, 0)));
            assert_eq!(empty.cursor(), None);
            empty.clear();
            empty.resize(2, 2);
            assert_eq!(empty, Grid::new(2, 2));
        }
    }

    #[test]
    fn fill_and_fill_with() {
        let mut grid = Grid::new(6, 3);
        let blue = Style::new().bg(Color::Indexed(4));
        grid.fill(1, 1, 3, 2, blue);
        assert_eq!(grid.cell(1, 1).map(|c| c.style), Some(blue));
        assert_eq!(grid.cell(3, 2).map(|c| c.style), Some(blue));
        assert_eq!(grid.cell(4, 1).map(|c| c.style), Some(Style::DEFAULT));
        assert_eq!(grid.cell(0, 1).map(|c| c.style), Some(Style::DEFAULT));
        // Clipped at the grid edge, no panic on sizes beyond it.
        grid.fill(4, 0, u16::MAX, u16::MAX, blue);
        assert_eq!(grid.cell(5, 2).map(|c| c.style), Some(blue));
        grid.fill(9, 9, 1, 1, blue);
        grid.fill_with(0, 0, 4, 1, "=", Style::DEFAULT);
        assert_eq!(grid.row_text(0), "====  ");
        // Wide filler: pairs, with a blank in the odd last column.
        let mut grid = Grid::new(6, 1);
        grid.fill_with(0, 0, 5, 1, "\u{6F22}", Style::DEFAULT);
        assert_eq!(grid.row_text(0), "\u{6F22}\u{6F22}  ");
        assert_pairs(&grid);
        // A control character fills blanks.
        grid.fill_with(0, 0, 6, 1, "\n", Style::DEFAULT);
        assert_eq!(grid.row_text(0), "      ");
        assert_pairs(&grid);
    }

    #[test]
    fn fill_over_the_edge_of_a_wide_cluster_repairs_it() {
        let mut grid = Grid::new(6, 1);
        grid.put(0, 0, "\u{6F22}\u{5B57}", Style::DEFAULT);
        let bold = Style::new().bold();
        grid.fill(1, 0, 2, 1, bold);
        assert_eq!(grid.row_text(0), "      ");
        let styles: Vec<Style> = grid.row(0).iter().map(|c| c.style).collect();
        assert_eq!(
            styles[..5],
            [Style::DEFAULT, bold, bold, Style::DEFAULT, Style::DEFAULT]
        );
        assert_pairs(&grid);
    }

    #[test]
    fn patch_style_keeps_text() {
        let mut grid = Grid::new(4, 1);
        grid.put(0, 0, "ab\u{6F22}", Style::new().fg(Color::Indexed(1)));
        grid.patch_style(0, 0, 4, 1, Style::new().bg(Color::Indexed(2)).bold());
        for x in 0..4 {
            let cell = grid.cell(x, 0).expect("cell exists");
            assert_eq!(cell.style.bg, Color::Indexed(2));
            assert!(cell.style.attrs.contains(Attrs::BOLD));
        }
        assert_eq!(grid.cell(0, 0).map(|c| c.style.fg), Some(Color::Indexed(1)));
        // Both halves of a wide cluster carry the same style.
        assert_eq!(grid.cell(3, 0).map(|c| c.style.fg), Some(Color::Indexed(1)));
        assert_eq!(grid.row_text(0), "ab\u{6F22}");
        grid.patch_style(10, 10, 5, 5, Style::new().bold());
    }

    #[test]
    fn clear_resets_cells_and_cursor() {
        let mut grid = Grid::new(4, 2);
        grid.put(0, 0, "abcd", Style::new().bold());
        grid.set_cursor(Some((1, 1)));
        assert_eq!(grid.cursor(), Some((1, 1)));
        grid.clear();
        assert_eq!(grid, Grid::new(4, 2));
    }

    #[test]
    fn cursor_outside_the_grid_hides_it() {
        let mut grid = Grid::new(4, 2);
        grid.set_cursor(Some((4, 0)));
        assert_eq!(grid.cursor(), None);
        grid.set_cursor(Some((3, 1)));
        assert_eq!(grid.cursor(), Some((3, 1)));
        grid.set_cursor(None);
        assert_eq!(grid.cursor(), None);
    }

    #[test]
    fn resize_keeps_overlap_and_blanks_the_rest() {
        let mut grid = Grid::new(4, 2);
        grid.put(0, 0, "abcd", Style::DEFAULT);
        grid.put(0, 1, "efgh", Style::DEFAULT);
        grid.set_cursor(Some((3, 1)));
        grid.resize(6, 3);
        assert_eq!(grid.size(), (6, 3));
        assert_eq!(grid.text_lines(), vec!["abcd", "efgh", ""]);
        assert_eq!(grid.cursor(), Some((3, 1)));
        grid.resize(2, 1);
        assert_eq!(grid.text_lines(), vec!["ab"]);
        assert_eq!(grid.cursor(), None);
        grid.resize(2, 1);
        assert_eq!(grid.text_lines(), vec!["ab"]);
        grid.resize(0, 0);
        assert_eq!(grid.size(), (0, 0));
        grid.resize(3, 3);
        assert_eq!(grid, Grid::new(3, 3));
    }

    #[test]
    fn resize_that_cuts_a_wide_cluster_blanks_it() {
        let mut grid = Grid::new(6, 1);
        grid.put(1, 0, "\u{6F22}\u{5B57}", Style::DEFAULT);
        grid.resize(4, 1);
        assert_eq!(grid.row_text(0), " \u{6F22} ");
        grid.resize(2, 1);
        assert_eq!(grid.row_text(0), "  ");
        assert_pairs(&grid);
    }
}
