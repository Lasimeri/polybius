//! Port of `apps/zcode-cli/packages/core/src/context/utils.ts`: token estimation.
//!
//! Lengths are JavaScript lengths (UTF-16 units), as `text.length` counts them.

use zc_shared::usage_stats::ESTIMATED_TOKEN_CHAR_DIVISOR;

/// Estimates the token count of `text` with the shared character divisor. CJK unified
/// ideographs (U+4E00 to U+9FFF) count as two estimated characters each, because they usually
/// take more tokens than Latin text. A rough estimate, good enough for debugging and
/// monitoring.
pub fn estimate_tokens(text: &str) -> u64 {
    let chinese = text
        .chars()
        .filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c))
        .count() as u64;
    let length = zc_json::utf16::len(text) as u64;
    let other = length - chinese;
    (chinese * 2 + other).div_ceil(ESTIMATED_TOKEN_CHAR_DIVISOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_text_counts_one_token_per_three_units_rounded_up() {
        let cases = [("", 0), ("a", 1), ("abc", 1), ("abcd", 2), ("\u{1f600}", 1)];
        for (text, tokens) in cases {
            assert_eq!(estimate_tokens(text), tokens, "{text:?}");
        }
    }

    #[test]
    fn ideographs_weigh_double() {
        // Two ideographs = four estimated characters, plus one Latin letter = five, so two.
        assert_eq!(estimate_tokens("\u{4e2d}\u{6587}a"), 2);
        assert_eq!(estimate_tokens("\u{4e2d}"), 1);
    }
}
