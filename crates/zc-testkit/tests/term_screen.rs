//! Cross-crate check that the test kit's [`Screen`] reads back what `zc-term` really emits.
//!
//! Grids are built with `zc_term::grid::Grid`, turned into bytes by `zc_term::diff` (a full
//! frame, then diffs of later frames), fed into `zc_testkit::pty_driver::Screen`, and every cell
//! of the screen is compared with the grid: text, width and style. A second test compares the
//! test kit's width table (`pty_driver::char_width`) with `zc_term::width::grapheme_width` over
//! every Unicode scalar value and pins the ranges where they disagree.

use zc_term::cell::{Attrs, Color, ColorDepth, Style};
use zc_term::diff::{DiffOptions, diff_with, full_with};
use zc_term::grid::Grid;
use zc_term::width::grapheme_width;
use zc_testkit::pty_driver::{self, Screen, char_width};

const TRUE_COLOR: DiffOptions = DiffOptions {
    color: ColorDepth::TrueColor,
};

fn kit_color(color: Color) -> pty_driver::Color {
    match color {
        Color::Default => pty_driver::Color::Default,
        Color::Indexed(index) => pty_driver::Color::Indexed(index),
        Color::Rgb(r, g, b) => pty_driver::Color::Rgb(r, g, b),
    }
}

/// The test kit's style for a `zc-term` style.
fn kit_style(style: Style) -> pty_driver::Style {
    let pairs = [
        (Attrs::BOLD, pty_driver::Attrs::BOLD),
        (Attrs::DIM, pty_driver::Attrs::DIM),
        (Attrs::ITALIC, pty_driver::Attrs::ITALIC),
        (Attrs::UNDERLINE, pty_driver::Attrs::UNDERLINE),
        (Attrs::REVERSE, pty_driver::Attrs::REVERSE),
        (Attrs::STRIKE, pty_driver::Attrs::STRIKE),
    ];
    let mut attrs = pty_driver::Attrs::default();
    for (ours, theirs) in pairs {
        if style.attrs.contains(ours) {
            attrs = attrs | theirs;
        }
    }
    pty_driver::Style {
        fg: kit_color(style.fg),
        bg: kit_color(style.bg),
        attrs,
    }
}

/// Every cell of `screen` against `grid`: the text of the rows, then per cell the text, the
/// width and the style; and the cursor. A blank grid cell may show as an erased screen cell
/// (empty text) or as a printed space (text `" "`): both look the same, so both count as blank.
fn assert_screen_shows(screen: &Screen, grid: &Grid, label: &str) {
    let (cols, rows) = grid.size();
    let screen_rows: Vec<String> = (0..usize::from(rows)).map(|y| screen.row_text(y)).collect();
    assert_eq!(screen_rows, grid.text_lines(), "{label}: row text");
    for y in 0..rows {
        for x in 0..cols {
            let ours = grid.cell(x, y).expect("cell inside the grid");
            let theirs = screen
                .cell(usize::from(y), usize::from(x))
                .expect("cell inside the screen");
            let text = if ours.is_blank() || ours.is_continuation() {
                ""
            } else {
                ours.text()
            };
            let shown = if theirs.text == " " {
                ""
            } else {
                theirs.text.as_str()
            };
            assert_eq!(
                (shown, theirs.width, theirs.style),
                (text, ours.width, kit_style(ours.style)),
                "{label}: cell x={x} y={y}"
            );
        }
    }
    let cursor = screen.cursor();
    match grid.cursor() {
        Some((x, y)) => assert_eq!(
            (cursor.col, cursor.row, cursor.visible),
            (usize::from(x), usize::from(y), true),
            "{label}: cursor"
        ),
        None => assert!(!cursor.visible, "{label}: the cursor is hidden"),
    }
}

/// A screen of the grid's size after a full frame of `grid`.
fn screen_after_full(grid: &Grid) -> Screen {
    let (cols, rows) = grid.size();
    let mut screen = Screen::new(rows, cols);
    let mut out = Vec::new();
    full_with(grid, &mut out, &TRUE_COLOR);
    screen.feed(&out);
    screen
}

#[test]
fn plain_text_reads_back() {
    let mut grid = Grid::new(24, 4);
    grid.put(0, 0, "hello world", Style::DEFAULT);
    grid.put(3, 2, "indented line", Style::DEFAULT);
    grid.put(20, 3, "edge-clipped", Style::DEFAULT);
    let screen = screen_after_full(&grid);
    assert_screen_shows(&screen, &grid, "plain text");
    assert_eq!(
        screen.render(),
        "hello world\n\n   indented line\n                    edge"
    );
}

#[test]
fn styles_read_back() {
    let mut grid = Grid::new(40, 6);
    let styles = [
        Style::DEFAULT.bold(),
        Style::DEFAULT.dim(),
        Style::DEFAULT.italic(),
        Style::DEFAULT.underline(),
        Style::DEFAULT.reverse(),
        Style::DEFAULT.strike(),
        Style::DEFAULT.fg(Color::Indexed(3)),
        Style::DEFAULT.fg(Color::Indexed(12)),
        Style::DEFAULT.fg(Color::Indexed(200)),
        Style::DEFAULT.bg(Color::Rgb(16, 32, 48)),
        Style::DEFAULT
            .fg(Color::Rgb(250, 128, 1))
            .bold()
            .underline(),
        Style::DEFAULT
            .fg(Color::Indexed(1))
            .bg(Color::Indexed(7))
            .italic(),
    ];
    for (n, style) in styles.iter().enumerate() {
        let n = u16::try_from(n).expect("few styles");
        grid.put((n % 4) * 10, n / 4, &format!("s{n}"), *style);
    }
    grid.put(0, 4, "mixed ", Style::DEFAULT);
    grid.put(6, 4, "red", Style::DEFAULT.fg(Color::Indexed(1)));
    grid.put(9, 4, " plain", Style::DEFAULT);
    grid.fill(0, 5, 12, 1, Style::DEFAULT.bg(Color::Indexed(4)));
    let screen = screen_after_full(&grid);
    assert_screen_shows(&screen, &grid, "styles");
}

#[test]
fn wide_and_combining_characters_read_back() {
    let mut grid = Grid::new(12, 6);
    grid.put(0, 0, "\u{4E2D}\u{6587}ab", Style::DEFAULT);
    grid.put(0, 1, "x\u{1F600}y", Style::DEFAULT.bold());
    grid.put(
        0,
        2,
        "\u{1F1EF}\u{1F1F5}\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
        Style::DEFAULT,
    );
    grid.put(0, 3, "e\u{301}a\u{308}\u{AC00}", Style::DEFAULT);
    grid.put(11, 4, "\u{4E2D}", Style::DEFAULT);
    grid.put(10, 5, "\u{4E2D}", Style::DEFAULT.fg(Color::Indexed(2)));
    let screen = screen_after_full(&grid);
    assert_screen_shows(&screen, &grid, "wide characters");
}

/// A bordered frame like the ones the interface draws.
fn framed(title: &str, lines: &[(&str, Style)], cols: u16, rows: u16) -> Grid {
    let mut grid = Grid::new(cols, rows);
    let border = Style::DEFAULT.fg(Color::Indexed(8));
    let inner = usize::from(cols - 2);
    grid.put(
        0,
        0,
        &format!("\u{250C}{}\u{2510}", "\u{2500}".repeat(inner)),
        border,
    );
    for y in 1..rows - 1 {
        grid.put(0, y, "\u{2502}", border);
        grid.put(cols - 1, y, "\u{2502}", border);
    }
    grid.put(
        0,
        rows - 1,
        &format!("\u{2514}{}\u{2518}", "\u{2500}".repeat(inner)),
        border,
    );
    grid.put(2, 0, title, Style::DEFAULT.bold());
    for (n, (text, style)) in lines.iter().enumerate() {
        let y = u16::try_from(n).expect("few lines") + 1;
        grid.put(2, y, text, *style);
    }
    grid
}

#[test]
fn a_full_frame_and_a_diffed_second_frame_read_back() {
    let first = framed(
        " polybius ",
        &[
            ("> read src/main.rs", Style::DEFAULT.fg(Color::Indexed(6))),
            ("  42 lines, \u{4E2D}\u{6587} ok", Style::DEFAULT),
            ("thinking...", Style::DEFAULT.italic().dim()),
        ],
        32,
        7,
    );
    let mut second = framed(
        " polybius \u{2713} ",
        &[
            ("> read src/main.rs", Style::DEFAULT.fg(Color::Indexed(6))),
            ("  43 lines, ok", Style::DEFAULT),
            (
                "done \u{1F600}",
                Style::DEFAULT.bold().fg(Color::Rgb(0, 200, 90)),
            ),
            ("$ ", Style::DEFAULT),
        ],
        32,
        7,
    );
    second.set_cursor(Some((4, 4)));
    let mut screen = screen_after_full(&first);
    assert_screen_shows(&screen, &first, "first frame");
    let mut out = Vec::new();
    diff_with(&first, &second, &mut out, &TRUE_COLOR);
    let mut whole = Vec::new();
    full_with(&second, &mut whole, &TRUE_COLOR);
    assert!(
        out.len() < whole.len(),
        "a diff is smaller than a full frame"
    );
    screen.feed(&out);
    assert_screen_shows(&screen, &second, "second frame");
}

/// A small deterministic generator (64-bit LCG) for the frame sequence below.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, below: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % below
    }
}

#[test]
fn a_sequence_of_diffed_frames_keeps_the_screen_equal_to_the_grid() {
    let pieces = [
        "abc",
        "\u{4E2D}",
        "\u{1F600}",
        "e\u{301}",
        "  ",
        "xyz123",
        "\u{2500}\u{2500}",
        "\u{AC00}a",
    ];
    let styles = [
        Style::DEFAULT,
        Style::DEFAULT.bold(),
        Style::DEFAULT.fg(Color::Indexed(1)),
        Style::DEFAULT.bg(Color::Rgb(9, 9, 99)),
        Style::DEFAULT.reverse().underline(),
    ];
    for seed in 0..8u64 {
        let mut random = Lcg(seed * 7919 + 1);
        let (cols, rows) = (20u16, 6u16);
        let mut previous = Grid::new(cols, rows);
        let mut screen = screen_after_full(&previous);
        for frame in 0..12 {
            let mut next = previous.clone();
            for _ in 0..random.next(8) {
                let x = u16::try_from(random.next(u64::from(cols))).expect("small");
                let y = u16::try_from(random.next(u64::from(rows))).expect("small");
                let piece = pieces[usize::try_from(random.next(8)).expect("small")];
                let style = styles[usize::try_from(random.next(5)).expect("small")];
                next.put(x, y, piece, style);
            }
            if random.next(4) == 0 {
                let y = u16::try_from(random.next(u64::from(rows))).expect("small");
                next.fill(0, y, cols, 1, Style::DEFAULT);
            }
            next.set_cursor(if random.next(2) == 0 {
                None
            } else {
                Some((
                    u16::try_from(random.next(u64::from(cols))).expect("small"),
                    u16::try_from(random.next(u64::from(rows))).expect("small"),
                ))
            });
            let mut out = Vec::new();
            diff_with(&previous, &next, &mut out, &TRUE_COLOR);
            screen.feed(&out);
            assert_screen_shows(&screen, &next, &format!("seed {seed} frame {frame}"));
            previous = next;
        }
    }
}

/// Runs of consecutive code points where the two width functions give the same pair of answers.
fn width_disagreements() -> Vec<(u32, u32, usize, usize)> {
    let mut runs: Vec<(u32, u32, usize, usize)> = Vec::new();
    let mut checked = 0usize;
    for code in 0..=0x10FFFFu32 {
        let Some(c) = char::from_u32(code) else {
            continue;
        };
        checked += 1;
        let term = grapheme_width(c.encode_utf8(&mut [0u8; 4]));
        let kit = char_width(c);
        if term == kit {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.1 + 1 == code && run.2 == term && run.3 == kit => run.1 = code,
            _ => runs.push((code, code, term, kit)),
        }
    }
    assert_eq!(
        checked,
        0x110000 - 0x800,
        "every scalar value but the surrogates"
    );
    runs
}

/// Every disagreement is printed (`-- --nocapture`); the counts per pair of answers and some
/// representative code points are pinned, so a change of either table shows up here.
///
/// Measured: 6923 code points in 420 runs. zc-term 0 / kit 1 (5353 in 366 runs): combining marks
/// of Indic, Arabic, Syriac and other scripts, soft hyphen and format characters that the kit's
/// zero-width table lacks. zc-term 2 / kit 1 (1325 in 18): Tangut components, Khitan, Yijing
/// hexagrams, Tai Xuan Jing symbols, newer emoji. zc-term 1 / kit 2 (205 in 30): unassigned
/// gaps inside the kit's wide ranges. zc-term 1 / kit 0 (30 in 2): the unassigned tails of
/// U+1AB0..U+1AFF and U+20D0..U+20FF. zc-term 0 / kit 2 (10 in 4): U+302A..U+302F, U+3099,
/// U+309A, U+3164, U+16FE4.
#[test]
fn the_width_tables_of_zc_term_and_the_test_kit_are_compared() {
    let runs = width_disagreements();
    let listing: Vec<String> = runs
        .iter()
        .map(|(first, last, term, kit)| {
            format!("U+{first:04X}..U+{last:04X} zc-term {term} kit {kit}")
        })
        .collect();
    let count = |pair: (usize, usize)| -> (u32, usize) {
        let matching: Vec<_> = runs.iter().filter(|run| (run.2, run.3) == pair).collect();
        (
            matching.iter().map(|run| run.1 - run.0 + 1).sum(),
            matching.len(),
        )
    };
    let total: u32 = runs.iter().map(|run| run.1 - run.0 + 1).sum();
    println!(
        "{total} code points in {} runs disagree:\n{}",
        runs.len(),
        listing.join("\n")
    );
    assert_eq!((total, runs.len()), (6923, 420));
    assert_eq!(count((0, 1)), (5353, 366));
    assert_eq!(count((2, 1)), (1325, 18));
    assert_eq!(count((1, 2)), (205, 30));
    assert_eq!(count((1, 0)), (30, 2));
    assert_eq!(count((0, 2)), (10, 4));
    let samples = [
        ('\u{AD}', 0, 1),
        ('\u{981}', 0, 1),
        ('\u{4DC0}', 2, 1),
        ('\u{1D300}', 2, 1),
        ('\u{3099}', 0, 2),
        ('\u{3164}', 0, 2),
        ('\u{FF00}', 1, 2),
        ('\u{20F1}', 1, 0),
    ];
    for (c, term, kit) in samples {
        assert_eq!(
            (grapheme_width(c.encode_utf8(&mut [0u8; 4])), char_width(c)),
            (term, kit),
            "U+{:04X}",
            u32::from(c)
        );
    }
    let agreed = [
        'a',
        '\u{E9}',
        '\u{4E2D}',
        '\u{AC00}',
        '\u{1F600}',
        '\u{301}',
        '\u{200D}',
        '\u{2500}',
        '\u{94D}',
    ];
    for c in agreed {
        assert_eq!(
            grapheme_width(c.encode_utf8(&mut [0u8; 4])),
            char_width(c),
            "U+{:04X}",
            u32::from(c)
        );
    }
}
