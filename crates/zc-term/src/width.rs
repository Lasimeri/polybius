//! Display width of text in terminal columns, and grapheme iteration.
//!
//! The unit of the terminal grid is the extended grapheme cluster (UAX #29, through
//! `unicode-segmentation`). The width of one cluster is decided by these rules, in order:
//!
//! 1. A cluster that starts with a control character (C0, DEL, C1, which includes `\t`, `\n`
//!    and `\r\n`) has width 0: control characters never reach the screen as cells.
//! 2. Otherwise the width is `unicode-width`'s width of the whole cluster string, which already
//!    treats well-formed emoji ZWJ sequences (family, couple, profession), emoji modifier
//!    sequences (skin tones), emoji presentation sequences (`U+FE0F`, keycaps) and regional
//!    indicator pairs (flags) as ONE glyph of width 2, a text presentation sequence (`U+FE0E`)
//!    of a default-emoji base as width 1, combining marks and default-ignorable characters
//!    (zero width joiner, zero width space, variation selectors alone) as width 0, and East
//!    Asian Wide and Fullwidth characters as width 2. East Asian Ambiguous characters are
//!    width 1 (the non-CJK context).
//! 3. The result is clamped to 2: a grid cell holds at most one wide glyph, so a cluster that
//!    unicode-width sums to more (a malformed run of wide characters joined by a ZWJ, a Khmer
//!    sign of width 3) occupies two columns.
//!
//! The width of a string is the sum of its cluster widths, not `unicode-width`'s string width,
//! so that the grid, the layout code and the wrap code can never disagree.

use unicode_segmentation::{GraphemeIndices, Graphemes, UnicodeSegmentation};
use unicode_width::UnicodeWidthStr;

/// Widest cell run one grapheme cluster may take.
pub const MAX_GRAPHEME_WIDTH: usize = 2;

/// Display width in columns (0, 1 or 2) of ONE grapheme cluster, by the rules in the module
/// documentation. The empty string has width 0. A string with several clusters is not an error
/// but is measured as one cluster (and so clamped to 2): use [`str_width`] for strings.
pub fn grapheme_width(grapheme: &str) -> usize {
    match grapheme.chars().next() {
        None => 0,
        Some(first) if first.is_control() => 0,
        Some(_) => UnicodeWidthStr::width(grapheme).min(MAX_GRAPHEME_WIDTH),
    }
}

/// Width of a string in columns: the sum of [`grapheme_width`] over its grapheme clusters.
pub fn str_width(text: &str) -> usize {
    graphemes(text).map(grapheme_width).sum()
}

/// Iterator over the extended grapheme clusters of `text` (double-ended: `.rev()` works).
pub fn graphemes(text: &str) -> Graphemes<'_> {
    text.graphemes(true)
}

/// Iterator over `(byte offset, cluster)` of the extended grapheme clusters of `text`.
pub fn grapheme_indices(text: &str) -> GraphemeIndices<'_> {
    text.grapheme_indices(true)
}

/// Iterator over `(cluster, width)` pairs.
pub fn grapheme_cells(text: &str) -> impl DoubleEndedIterator<Item = (&str, usize)> {
    graphemes(text).map(|g| (g, grapheme_width(g)))
}

/// True when the cluster is something the grid never stores as text: empty, or starting with a
/// control character.
pub fn is_unprintable(grapheme: &str) -> bool {
    grapheme.chars().next().is_none_or(char::is_control)
}

/// Splits `text` at the largest prefix whose width is at most `max_cols`. Returns the prefix, the
/// rest and the width of the prefix. Zero-width clusters directly after the cut stay in the rest.
/// A wide cluster that does not fit starts the rest.
pub fn split_at_width(text: &str, max_cols: usize) -> (&str, &str, usize) {
    let mut used = 0usize;
    for (offset, cluster) in grapheme_indices(text) {
        let width = grapheme_width(cluster);
        if used + width > max_cols {
            return (&text[..offset], &text[offset..], used);
        }
        used += width;
    }
    (text, "", used)
}

/// The longest prefix of `text` that fits in `max_cols` columns, and its width.
pub fn truncate_to_width(text: &str, max_cols: usize) -> (&str, usize) {
    let (head, _, used) = split_at_width(text, max_cols);
    (head, used)
}

/// The byte offset of the grapheme boundary at or before `byte_index` (clamped to the string).
pub fn floor_grapheme_boundary(text: &str, byte_index: usize) -> usize {
    let target = byte_index.min(text.len());
    let mut boundary = 0usize;
    for (offset, _) in grapheme_indices(text) {
        if offset > target {
            break;
        }
        boundary = offset;
    }
    if target == text.len() {
        text.len()
    } else {
        boundary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    const FLAG_JP: &str = "\u{1F1EF}\u{1F1F5}";
    const THUMBS_TONE: &str = "\u{1F44D}\u{1F3FD}";
    const KEYCAP_1: &str = "1\u{FE0F}\u{20E3}";
    const HEART_EMOJI: &str = "\u{2764}\u{FE0F}";
    const E_ACUTE_COMBINING: &str = "e\u{0301}";

    #[test]
    fn ascii_is_one_column() {
        assert_eq!(grapheme_width("a"), 1);
        assert_eq!(grapheme_width(" "), 1);
        assert_eq!(str_width("hello"), 5);
        assert_eq!(str_width(""), 0);
    }

    #[test]
    fn controls_are_zero_width() {
        for control in ["\t", "\n", "\r", "\r\n", "\u{1b}", "\u{7f}", "\u{85}", "\0"] {
            assert_eq!(grapheme_width(control), 0, "{control:?}");
            assert!(is_unprintable(control));
        }
        assert!(is_unprintable(""));
        assert!(!is_unprintable("a"));
        assert_eq!(str_width("a\tb\n"), 2);
    }

    #[test]
    fn combining_marks_join_their_base() {
        assert_eq!(graphemes(E_ACUTE_COMBINING).count(), 1);
        assert_eq!(grapheme_width(E_ACUTE_COMBINING), 1);
        assert_eq!(str_width("e\u{0301}e\u{0301}"), 2);
        // A mark with no base is a cluster of width 0.
        assert_eq!(grapheme_width("\u{0301}"), 0);
    }

    #[test]
    fn east_asian_wide_and_fullwidth() {
        assert_eq!(grapheme_width("\u{6F22}"), 2);
        assert_eq!(grapheme_width("\u{FF21}"), 2);
        assert_eq!(str_width("\u{6F22}\u{5B57}ab"), 6);
        // Halfwidth katakana is narrow.
        assert_eq!(grapheme_width("\u{FF76}"), 1);
        // Ambiguous width stays narrow (non-CJK context).
        assert_eq!(grapheme_width("\u{00B1}"), 1);
    }

    #[test]
    fn hangul_jamo_sequence_is_one_double_cell() {
        let syllable = "\u{1112}\u{1161}\u{11AB}";
        assert_eq!(graphemes(syllable).count(), 1);
        assert_eq!(grapheme_width(syllable), 2);
        assert_eq!(grapheme_width("\u{D55C}"), 2);
    }

    #[test]
    fn emoji_are_double_width() {
        assert_eq!(grapheme_width("\u{1F600}"), 2);
        assert_eq!(grapheme_width("\u{2705}"), 2);
    }

    #[test]
    fn emoji_zwj_sequence_is_one_cluster_of_width_two() {
        assert_eq!(graphemes(FAMILY).count(), 1);
        assert_eq!(grapheme_width(FAMILY), 2);
        let couple = "\u{1F469}\u{200D}\u{2764}\u{FE0F}\u{200D}\u{1F468}";
        assert_eq!(graphemes(couple).count(), 1);
        assert_eq!(grapheme_width(couple), 2);
        assert_eq!(str_width(&format!("a{FAMILY}b")), 4);
    }

    #[test]
    fn emoji_modifier_flag_and_keycap_sequences() {
        assert_eq!(graphemes(THUMBS_TONE).count(), 1);
        assert_eq!(grapheme_width(THUMBS_TONE), 2);
        assert_eq!(graphemes(FLAG_JP).count(), 1);
        assert_eq!(grapheme_width(FLAG_JP), 2);
        assert_eq!(graphemes(KEYCAP_1).count(), 1);
        assert_eq!(grapheme_width(KEYCAP_1), 2);
    }

    #[test]
    fn presentation_selectors() {
        // U+2764 alone is a narrow symbol; with VS16 it is an emoji presentation sequence.
        assert_eq!(grapheme_width("\u{2764}"), 1);
        assert_eq!(grapheme_width(HEART_EMOJI), 2);
        // VS15 requests text presentation of a default-emoji base: width 1.
        assert_eq!(grapheme_width("\u{231A}\u{FE0E}"), 1);
    }

    #[test]
    fn zero_width_joiner_and_space_alone_are_zero() {
        assert_eq!(grapheme_width("\u{200D}"), 0);
        assert_eq!(grapheme_width("\u{200B}"), 0);
        assert_eq!(grapheme_width("\u{FE0F}"), 0);
    }

    #[test]
    fn clusters_never_exceed_two_columns() {
        // Two emoji joined by a ZWJ form one cluster (UAX #29 GB11), one double cell.
        let joined = "\u{1F642}\u{200D}\u{1F642}";
        assert_eq!(graphemes(joined).count(), 1);
        assert_eq!(grapheme_width(joined), 2);
        // An ideograph followed by a ZWJ is two clusters: the ZWJ attaches to the first.
        assert_eq!(graphemes("\u{6F22}\u{200D}\u{5B57}").count(), 2);
        // Khmer sign beyyal has width 3 in unicode-width.
        assert_eq!(grapheme_width("\u{17D8}"), 2);
    }

    #[test]
    fn split_and_truncate_by_width() {
        assert_eq!(split_at_width("abcdef", 3), ("abc", "def", 3));
        assert_eq!(split_at_width("abc", 10), ("abc", "", 3));
        assert_eq!(split_at_width("abc", 0), ("", "abc", 0));
        // A wide cluster that does not fit starts the rest.
        assert_eq!(split_at_width("a\u{6F22}b", 2), ("a", "\u{6F22}b", 1));
        assert_eq!(split_at_width("a\u{6F22}b", 3), ("a\u{6F22}", "b", 3));
        assert_eq!(
            truncate_to_width("e\u{0301}x\u{6F22}", 2),
            ("e\u{0301}x", 2)
        );
        assert_eq!(truncate_to_width(FAMILY, 1), ("", 0));
    }

    #[test]
    fn grapheme_iteration_forms() {
        let text = "a\u{6F22}e\u{0301}";
        let cells: Vec<(&str, usize)> = grapheme_cells(text).collect();
        assert_eq!(cells, vec![("a", 1), ("\u{6F22}", 2), ("e\u{0301}", 1)]);
        let backwards: Vec<&str> = graphemes(text).rev().collect();
        assert_eq!(backwards, vec!["e\u{0301}", "\u{6F22}", "a"]);
        let offsets: Vec<usize> = grapheme_indices(text).map(|(i, _)| i).collect();
        assert_eq!(offsets, vec![0, 1, 4]);
    }

    #[test]
    fn floor_boundary_never_splits_a_cluster() {
        let text = "ae\u{0301}b";
        assert_eq!(floor_grapheme_boundary(text, 0), 0);
        assert_eq!(floor_grapheme_boundary(text, 1), 1);
        assert_eq!(floor_grapheme_boundary(text, 2), 1);
        assert_eq!(floor_grapheme_boundary(text, 3), 1);
        assert_eq!(floor_grapheme_boundary(text, 4), 4);
        assert_eq!(floor_grapheme_boundary(text, 99), text.len());
        assert_eq!(floor_grapheme_boundary("", 5), 0);
    }
}
