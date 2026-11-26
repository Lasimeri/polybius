//! Port of `apps/zcode-cli/packages/tui/src/app-terminal-width.ts`: display widths with the TUI's
//! own East Asian wide ranges, truncation with `...` and word-wrapped line counts.

const TRUNCATION_SUFFIX: &str = "...";
const INTER_WORD_SPACE_WIDTH: usize = 1;

/// `value` cut to `max_cells` columns with a trailing `...` when it is wider.
pub fn truncate_display(value: &str, max_cells: usize) -> String {
    if display_width(value) <= max_cells {
        return value.to_string();
    }
    if max_cells <= TRUNCATION_SUFFIX.len() {
        // `value.slice(0, maxCells)` counts UTF-16 units.
        return zc_json::utf16::slice(value, 0, max_cells as i64);
    }
    let mut cells = 0usize;
    let mut output = String::new();
    for c in value.chars() {
        let width = terminal_char_width(c);
        if cells + width > max_cells - TRUNCATION_SUFFIX.len() {
            break;
        }
        output.push(c);
        cells += width;
    }
    format!("{output}{TRUNCATION_SUFFIX}")
}

/// The rows `value` takes when wrapped by words at `max_cells` columns.
pub fn word_wrapped_line_count(value: &str, max_cells: f64) -> usize {
    let width_limit = (max_cells.floor() as usize).max(1);
    let mut line_count = 0usize;
    for paragraph in value
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
    {
        let words: Vec<&str> = paragraph.split_whitespace().collect();
        if words.is_empty() {
            line_count += 1;
            continue;
        }
        let mut current_line_width = 0usize;
        for word in words {
            let word_width = display_width(word);
            if current_line_width == 0 {
                line_count += wrapped_token_line_count(word_width, width_limit) - 1;
                current_line_width = wrapped_token_remainder_width(word_width, width_limit);
                continue;
            }
            let next_line_width = current_line_width + INTER_WORD_SPACE_WIDTH + word_width;
            if next_line_width <= width_limit {
                current_line_width = next_line_width;
                continue;
            }
            line_count += 1;
            line_count += wrapped_token_line_count(word_width, width_limit) - 1;
            current_line_width = wrapped_token_remainder_width(word_width, width_limit);
        }
        line_count += 1;
    }
    line_count
}

/// The display width of `value` in columns.
pub fn display_width(value: &str) -> usize {
    value.chars().map(terminal_char_width).sum()
}

fn terminal_char_width(c: char) -> usize {
    let code = u32::from(c);
    if code == 0 || code < 32 || (0x7f..0xa0).contains(&code) {
        return 0;
    }
    let wide = code >= 0x1100
        && (code <= 0x115f
            || code == 0x2329
            || code == 0x232a
            || (0x2e80..=0xa4cf).contains(&code)
            || (0xac00..=0xd7a3).contains(&code)
            || (0xf900..=0xfaff).contains(&code)
            || (0xfe10..=0xfe19).contains(&code)
            || (0xfe30..=0xfe6f).contains(&code)
            || (0xff00..=0xff60).contains(&code)
            || (0xffe0..=0xffe6).contains(&code));
    if wide { 2 } else { 1 }
}

fn wrapped_token_line_count(width: usize, width_limit: usize) -> usize {
    width.div_ceil(width_limit).max(1)
}

fn wrapped_token_remainder_width(width: usize, width_limit: usize) -> usize {
    if width == 0 {
        return 0;
    }
    match width % width_limit {
        0 => width_limit,
        remainder => remainder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_keeps_the_suffix_inside_the_limit() {
        assert_eq!(truncate_display("hello", 10), "hello");
        assert_eq!(truncate_display("hello world", 8), "hello...");
        assert_eq!(truncate_display("hello", 2), "he");
        assert_eq!(
            truncate_display("\u{4e2d}\u{6587}\u{5b57}\u{5e55}", 7),
            "\u{4e2d}\u{6587}..."
        );
        assert_eq!(display_width("a\u{4e2d}\u{7}"), 3);
    }

    #[test]
    fn word_wrapping_counts_rows() {
        // "one two" fills the 7 columns exactly; "three" starts the second row.
        assert_eq!(word_wrapped_line_count("one two three", 7.0), 2);
        assert_eq!(word_wrapped_line_count("one two three", 6.0), 3);
        assert_eq!(word_wrapped_line_count("one two", 80.0), 1);
        assert_eq!(word_wrapped_line_count("a\n\nb", 80.0), 3);
        assert_eq!(word_wrapped_line_count("abcdefghij", 4.0), 3);
    }
}
