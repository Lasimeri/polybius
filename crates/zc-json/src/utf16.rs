//! UTF-16 views of Rust strings: JavaScript counts string length and positions in UTF-16 code
//! units, Rust in UTF-8 bytes. Every function here answers what `.length`, `.slice(a, b)` and
//! index arithmetic would answer in JavaScript.
//!
//! No TypeScript file is ported here. A Rust `str` can never hold a lone surrogate, so where
//! JavaScript would produce one (a slice that cuts an astral character in half) this module
//! produces U+FFFD, the same character `TextEncoder` or `toWellFormed()` would give. Test
//! vectors were observed with `bun` (`lanes/f03/obs_utf16.mjs`).

const REPLACEMENT: char = '\u{FFFD}';

/// `s.length`: the number of UTF-16 code units. Characters above U+FFFF count as two.
pub fn len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// The code units of `s`, as `charCodeAt` would read them.
pub fn code_units(s: &str) -> impl Iterator<Item = u16> + '_ {
    s.encode_utf16()
}

/// A string from UTF-16 code units; lone surrogates become U+FFFD.
pub fn from_code_units(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// Resolves a JavaScript `slice` index (negative counts from the end, clamped to `0..=len`).
fn resolve(len: usize, index: i64) -> usize {
    let len_i = i64::try_from(len).unwrap_or(i64::MAX);
    let resolved = if index < 0 {
        len_i.saturating_add(index).max(0)
    } else {
        index.min(len_i)
    };
    usize::try_from(resolved).unwrap_or(len)
}

/// `s.slice(start, end)`: indices are UTF-16 code units, negative indices count from the end,
/// both are clamped to the string, and an empty range gives an empty string. A cut through an
/// astral character keeps the surviving half as U+FFFD.
pub fn slice(s: &str, start: i64, end: i64) -> String {
    let total = len(s);
    let from = resolve(total, start);
    let to = resolve(total, end);
    if from >= to {
        return String::new();
    }
    let mut out = String::with_capacity(to - from);
    let mut position = 0usize;
    for c in s.chars() {
        if position >= to {
            break;
        }
        let width = c.len_utf16();
        let next = position + width;
        if next > from {
            if width == 1 {
                out.push(c);
            } else {
                // Units `position` (high half) and `position + 1` (low half).
                let high = position >= from && position < to;
                let low = position + 1 >= from && position + 1 < to;
                match (high, low) {
                    (true, true) => out.push(c),
                    (false, false) => {}
                    _ => out.push(REPLACEMENT),
                }
            }
        }
        position = next;
    }
    out
}

/// `s.slice(start)`: from `start` to the end of the string.
pub fn slice_from(s: &str, start: i64) -> String {
    slice(s, start, i64::MAX)
}

/// The longest prefix of `s` of at most `max_units` UTF-16 code units that does not split a
/// surrogate pair (the safe form of `s.slice(0, max_units)`).
pub fn truncate(s: &str, max_units: usize) -> &str {
    let mut units = 0usize;
    for (byte, c) in s.char_indices() {
        units += c.len_utf16();
        if units > max_units {
            return &s[..byte];
        }
    }
    s
}

/// The UTF-16 offset of the `char_index`-th character (code point) of `s`. An index past the
/// last character gives the length in code units.
pub fn char_index_to_utf16(s: &str, char_index: usize) -> usize {
    s.chars().take(char_index).map(char::len_utf16).sum()
}

/// The index of the character (code point) that contains UTF-16 offset `unit_index`. An offset
/// at or past the end gives the number of characters.
pub fn utf16_to_char_index(s: &str, unit_index: usize) -> usize {
    let mut units = 0usize;
    for (index, c) in s.chars().enumerate() {
        if units + c.len_utf16() > unit_index {
            return index;
        }
        units += c.len_utf16();
    }
    s.chars().count()
}

/// The byte index in `s` of the character that contains UTF-16 offset `unit_index`. An offset
/// inside a surrogate pair maps to the start of that character; an offset at or past the end
/// gives `s.len()`. The result is always a char boundary, so it is safe to slice with.
pub fn utf16_to_byte_index(s: &str, unit_index: usize) -> usize {
    let mut units = 0usize;
    for (byte, c) in s.char_indices() {
        if units + c.len_utf16() > unit_index {
            return byte;
        }
        units += c.len_utf16();
    }
    s.len()
}

/// The UTF-16 offset of byte index `byte_index`. An index inside a multi-byte character counts
/// that character as not yet started; an index past the end gives the length in code units.
pub fn byte_index_to_utf16(s: &str, byte_index: usize) -> usize {
    let mut units = 0usize;
    for (byte, c) in s.char_indices() {
        if byte + c.len_utf8() > byte_index {
            return units;
        }
        units += c.len_utf16();
    }
    units
}

/// `s.charCodeAt(index)`: the code unit at a UTF-16 offset, or `None` past the end.
pub fn code_unit_at(s: &str, index: usize) -> Option<u16> {
    s.encode_utf16().nth(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn len_counts_utf16_units() {
        let vectors: &[(&str, usize)] = &[
            ("", 0),
            ("abc", 3),
            ("h\u{e9}llo", 5),
            ("\u{4e2d}\u{6587}", 2),
            ("a\u{1f600}b", 4),
            ("\u{1f600}", 2),
            ("\u{1f600}\u{1f600}", 4),
            ("e\u{301}", 2),
            ("\u{10ffff}x", 3),
            ("a\u{1f468}\u{200d}\u{1f469}b", 7),
        ];
        for (text, expected) in vectors {
            assert_eq!(len(text), *expected, "{text:?}");
        }
    }

    #[test]
    fn slice_matches_observed_javascript() {
        // (text, start, end (None = to the end), JS result with lone surrogates as U+FFFD)
        let vectors: &[(&str, i64, Option<i64>, &str)] = &[
            ("a\u{1f600}b", 0, Some(1), "a"),
            ("a\u{1f600}b", 1, Some(2), "\u{fffd}"),
            ("a\u{1f600}b", 0, Some(3), "a\u{1f600}"),
            ("a\u{1f600}b", 1, Some(3), "\u{1f600}"),
            ("a\u{1f600}b", 2, Some(4), "\u{fffd}b"),
            ("a\u{1f600}b", -1, None, "b"),
            ("a\u{1f600}b", -2, None, "\u{fffd}b"),
            ("a\u{1f600}b", 0, Some(-1), "a\u{1f600}"),
            ("a\u{1f600}b", -3, Some(-1), "\u{1f600}"),
            ("a\u{1f600}b", 3, Some(1), ""),
            ("a\u{1f600}b", 5, Some(5), ""),
            ("a\u{1f600}b", 100, Some(200), ""),
            ("a\u{1f600}b", 0, Some(100), "a\u{1f600}b"),
            ("a\u{1f600}b", -100, Some(2), "a\u{fffd}"),
            ("a\u{1f600}b", 1, None, "\u{1f600}b"),
            ("a\u{1f600}b", 0, None, "a\u{1f600}b"),
            ("a\u{1f600}b", 2, Some(3), "\u{fffd}"),
            ("\u{1f600}\u{1f600}", 0, Some(1), "\u{fffd}"),
            ("\u{1f600}\u{1f600}", 1, Some(2), "\u{fffd}"),
            ("\u{1f600}\u{1f600}", 0, Some(3), "\u{1f600}\u{fffd}"),
            ("\u{1f600}\u{1f600}", 1, Some(3), "\u{fffd}\u{fffd}"),
            ("\u{1f600}\u{1f600}", 2, Some(4), "\u{1f600}"),
            ("\u{1f600}\u{1f600}", -1, None, "\u{fffd}"),
            ("\u{1f600}\u{1f600}", -2, None, "\u{1f600}"),
            ("\u{1f600}\u{1f600}", 0, Some(-1), "\u{1f600}\u{fffd}"),
            ("\u{1f600}\u{1f600}", -3, Some(-1), "\u{fffd}\u{fffd}"),
            ("\u{1f600}\u{1f600}", -100, Some(2), "\u{1f600}"),
            ("\u{1f600}\u{1f600}", 1, None, "\u{fffd}\u{1f600}"),
            ("\u{1f600}\u{1f600}", 2, Some(3), "\u{fffd}"),
            ("h\u{e9}llo", 1, Some(3), "\u{e9}l"),
            ("h\u{e9}llo", -2, None, "lo"),
            ("h\u{e9}llo", 0, Some(-1), "h\u{e9}ll"),
            ("h\u{e9}llo", -3, Some(-1), "ll"),
            ("h\u{e9}llo", 100, Some(200), ""),
            ("h\u{e9}llo", 1, None, "\u{e9}llo"),
            ("\u{10ffff}x", 0, Some(1), "\u{fffd}"),
            ("\u{10ffff}x", 1, Some(3), "\u{fffd}x"),
            ("\u{10ffff}x", 0, Some(3), "\u{10ffff}x"),
            ("\u{10ffff}x", -2, None, "\u{fffd}x"),
            ("\u{10ffff}x", 0, Some(-1), "\u{10ffff}"),
            ("", 0, Some(1), ""),
            ("", -1, None, ""),
            ("", -100, Some(2), ""),
        ];
        for (text, start, end, expected) in vectors {
            let actual = match end {
                Some(end) => slice(text, *start, *end),
                None => slice_from(text, *start),
            };
            assert_eq!(&actual, expected, "{text:?}.slice({start}, {end:?})");
        }
    }

    #[test]
    fn slice_extremes_do_not_overflow() {
        assert_eq!(slice("abc", i64::MIN, i64::MAX), "abc");
        assert_eq!(slice("abc", i64::MAX, i64::MIN), "");
        assert_eq!(slice("abc", i64::MIN, i64::MIN), "");
        assert_eq!(slice_from("abc", i64::MIN), "abc");
    }

    #[test]
    fn truncate_matches_the_longest_whole_character_prefix() {
        let vectors: &[(&str, usize, &str)] = &[
            ("a\u{1f600}b", 0, ""),
            ("a\u{1f600}b", 1, "a"),
            ("a\u{1f600}b", 2, "a"),
            ("a\u{1f600}b", 3, "a\u{1f600}"),
            ("a\u{1f600}b", 4, "a\u{1f600}b"),
            ("a\u{1f600}b", 100, "a\u{1f600}b"),
            ("\u{1f600}\u{1f600}", 0, ""),
            ("\u{1f600}\u{1f600}", 1, ""),
            ("\u{1f600}\u{1f600}", 2, "\u{1f600}"),
            ("\u{1f600}\u{1f600}", 3, "\u{1f600}"),
            ("\u{1f600}\u{1f600}", 4, "\u{1f600}\u{1f600}"),
            ("h\u{e9}llo", 2, "h\u{e9}"),
            ("h\u{e9}llo", 5, "h\u{e9}llo"),
            ("h\u{e9}llo", 100, "h\u{e9}llo"),
        ];
        for (text, max, expected) in vectors {
            assert_eq!(truncate(text, *max), *expected, "{text:?} max {max}");
        }
    }

    #[test]
    fn index_conversions_round_trip_on_character_starts() {
        let text = "a\u{1f600}b\u{e9}";
        // chars: a(0) \u{1f600}(1) b(2) \u{e9}(3); utf16 starts 0 1 3 4; byte starts 0 1 5 6.
        assert_eq!(char_index_to_utf16(text, 0), 0);
        assert_eq!(char_index_to_utf16(text, 1), 1);
        assert_eq!(char_index_to_utf16(text, 2), 3);
        assert_eq!(char_index_to_utf16(text, 3), 4);
        assert_eq!(char_index_to_utf16(text, 4), 5);
        assert_eq!(char_index_to_utf16(text, 99), 5);
        assert_eq!(utf16_to_char_index(text, 0), 0);
        assert_eq!(utf16_to_char_index(text, 1), 1);
        assert_eq!(utf16_to_char_index(text, 2), 1);
        assert_eq!(utf16_to_char_index(text, 3), 2);
        assert_eq!(utf16_to_char_index(text, 5), 4);
        assert_eq!(utf16_to_char_index(text, 99), 4);
        assert_eq!(utf16_to_byte_index(text, 0), 0);
        assert_eq!(utf16_to_byte_index(text, 1), 1);
        assert_eq!(utf16_to_byte_index(text, 2), 1);
        assert_eq!(utf16_to_byte_index(text, 3), 5);
        assert_eq!(utf16_to_byte_index(text, 4), 6);
        assert_eq!(utf16_to_byte_index(text, 5), 8);
        assert_eq!(utf16_to_byte_index(text, 99), 8);
        assert_eq!(byte_index_to_utf16(text, 0), 0);
        assert_eq!(byte_index_to_utf16(text, 1), 1);
        assert_eq!(byte_index_to_utf16(text, 3), 1);
        assert_eq!(byte_index_to_utf16(text, 5), 3);
        assert_eq!(byte_index_to_utf16(text, 6), 4);
        assert_eq!(byte_index_to_utf16(text, 8), 5);
        assert_eq!(byte_index_to_utf16(text, 99), 5);
    }

    #[test]
    fn utf16_to_byte_index_is_always_a_char_boundary() {
        let text = "x\u{1f600}\u{4e2d}y";
        for unit in 0..=len(text) + 2 {
            let byte = utf16_to_byte_index(text, unit);
            assert!(text.is_char_boundary(byte), "unit {unit} gave byte {byte}");
        }
    }

    #[test]
    fn code_unit_helpers() {
        assert_eq!(code_unit_at("a\u{1f600}", 0), Some(0x61));
        assert_eq!(code_unit_at("a\u{1f600}", 1), Some(0xd83d));
        assert_eq!(code_unit_at("a\u{1f600}", 2), Some(0xde00));
        assert_eq!(code_unit_at("a\u{1f600}", 3), None);
        let units: Vec<u16> = code_units("a\u{1f600}").collect();
        assert_eq!(units, [0x61, 0xd83d, 0xde00]);
        assert_eq!(from_code_units(&units), "a\u{1f600}");
        assert_eq!(from_code_units(&[0x61, 0xd83d]), "a\u{fffd}");
        assert_eq!(from_code_units(&[0xde00, 0x62]), "\u{fffd}b");
    }
}
