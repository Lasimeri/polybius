//! Port of `apps/zcode-cli/packages/core/src/tool/edit-matchers.ts`: how the Edit tool finds
//! the text to replace when the model's `old_string` is not in the file character for
//! character. The matchers are tried in a fixed order, from exact to loose.
//!
//! JavaScript strings are sequences of UTF-16 code units; where the original's behaviour depends
//! on that (lengths in the similarity measure, `\uXXXX` escapes, the count of matches of an
//! empty search), the port counts the same units.

use std::sync::OnceLock;

use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;

/// The way the text was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditMatchStrategy {
    /// `exact`: character for character.
    Exact,
    /// `quote_normalized`: curly and straight quotes count as the same.
    QuoteNormalized,
    /// `line_number_prefix_stripped`: the search carried the line numbers of a Read result.
    LineNumberPrefixStripped,
    /// `escape_normalized`: the search wrote `\n`, `\t`, `\"` and the like as two characters.
    EscapeNormalized,
    /// `unicode_escape_normalized`: the search wrote characters as `\uXXXX`.
    UnicodeEscapeNormalized,
    /// `line_trimmed`: every line matches after trimming.
    LineTrimmed,
    /// `indentation_flexible`: the block matches after removing its common indentation.
    IndentationFlexible,
    /// `block_anchor`: the first and last line match and the lines between are similar.
    BlockAnchor,
}

impl EditMatchStrategy {
    /// The name the original uses.
    pub fn as_str(self) -> &'static str {
        match self {
            EditMatchStrategy::Exact => "exact",
            EditMatchStrategy::QuoteNormalized => "quote_normalized",
            EditMatchStrategy::LineNumberPrefixStripped => "line_number_prefix_stripped",
            EditMatchStrategy::EscapeNormalized => "escape_normalized",
            EditMatchStrategy::UnicodeEscapeNormalized => "unicode_escape_normalized",
            EditMatchStrategy::LineTrimmed => "line_trimmed",
            EditMatchStrategy::IndentationFlexible => "indentation_flexible",
            EditMatchStrategy::BlockAnchor => "block_anchor",
        }
    }

    /// The loose matchers, which are not used for `replace_all`.
    fn is_broad(self) -> bool {
        matches!(
            self,
            EditMatchStrategy::LineTrimmed
                | EditMatchStrategy::IndentationFlexible
                | EditMatchStrategy::BlockAnchor
        )
    }
}

/// What the search for `old_string` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditMatchResult {
    /// One text was found (possibly at several places).
    Matched {
        /// The text as it stands in the file.
        actual_string: String,
        /// The matcher that found it.
        strategy: EditMatchStrategy,
        /// How many places matched.
        candidate_count: usize,
    },
    /// The matcher found places with different texts.
    Ambiguous {
        /// The matcher that found them.
        strategy: EditMatchStrategy,
        /// How many places matched.
        candidate_count: usize,
    },
    /// Nothing matched.
    NotFound,
}

const BLOCK_ANCHOR_MIN_SIMILARITY: f64 = 0.8;
const LEFT_SINGLE_CURLY_QUOTE: char = '\u{2018}';
const RIGHT_SINGLE_CURLY_QUOTE: char = '\u{2019}';
const LEFT_DOUBLE_CURLY_QUOTE: char = '\u{201c}';
const RIGHT_DOUBLE_CURLY_QUOTE: char = '\u{201d}';

/// The matchers after `exact`, in the order they are tried.
const FALLBACK_STRATEGIES: [EditMatchStrategy; 7] = [
    EditMatchStrategy::QuoteNormalized,
    EditMatchStrategy::LineNumberPrefixStripped,
    EditMatchStrategy::EscapeNormalized,
    EditMatchStrategy::UnicodeEscapeNormalized,
    EditMatchStrategy::LineTrimmed,
    EditMatchStrategy::IndentationFlexible,
    EditMatchStrategy::BlockAnchor,
];

/// One place that matched: the text as it stands in the file. (The original also records the
/// offset of the place; nothing reads it.)
#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    value: String,
}

/// Finds `search` in `content`: exactly, or with the first looser matcher that finds anything.
pub fn find_edit_match(content: &str, search: &str, replace_all: bool) -> EditMatchResult {
    let exact = collect_exact_candidates(content, search);
    if !exact.is_empty() {
        return to_match_result(EditMatchStrategy::Exact, exact);
    }

    for strategy in FALLBACK_STRATEGIES {
        if replace_all && strategy.is_broad() {
            continue;
        }
        let candidates = collect_candidates(strategy, content, search);
        if candidates.is_empty() {
            continue;
        }
        return to_match_result(strategy, candidates);
    }

    EditMatchResult::NotFound
}

/// Windows line ends become `\n`.
pub fn normalize_line_endings(content: &str) -> String {
    content.replace("\r\n", "\n")
}

/// The replacement as it must be written for a match of `strategy`: a search that spelled
/// control characters as escapes gets its replacement unescaped the same way.
pub fn normalize_replacement_for_match(strategy: EditMatchStrategy, new_string: &str) -> String {
    if strategy == EditMatchStrategy::EscapeNormalized {
        unescape_visible_characters(new_string)
    } else {
        new_string.to_string()
    }
}

/// When the file's text has curly quotes where the search had straight ones, the replacement
/// gets curly quotes too.
pub fn preserve_quote_style(old_string: &str, actual_old_string: &str, new_string: &str) -> String {
    if old_string == actual_old_string {
        return new_string.to_string();
    }

    let mut result = new_string.to_string();
    if actual_old_string.contains(LEFT_DOUBLE_CURLY_QUOTE)
        || actual_old_string.contains(RIGHT_DOUBLE_CURLY_QUOTE)
    {
        result = apply_curly_double_quotes(&result);
    }
    if actual_old_string.contains(LEFT_SINGLE_CURLY_QUOTE)
        || actual_old_string.contains(RIGHT_SINGLE_CURLY_QUOTE)
    {
        result = apply_curly_single_quotes(&result);
    }
    result
}

fn collect_candidates(strategy: EditMatchStrategy, content: &str, search: &str) -> Vec<Candidate> {
    match strategy {
        EditMatchStrategy::Exact => collect_exact_candidates(content, search),
        EditMatchStrategy::QuoteNormalized => collect_quote_normalized_candidates(content, search),
        EditMatchStrategy::LineNumberPrefixStripped => {
            collect_line_number_prefix_candidates(content, search)
        }
        EditMatchStrategy::EscapeNormalized => {
            collect_escape_normalized_candidates(content, search)
        }
        EditMatchStrategy::UnicodeEscapeNormalized => {
            collect_unicode_escape_normalized_candidates(content, search)
        }
        EditMatchStrategy::LineTrimmed => collect_line_trimmed_candidates(content, search),
        EditMatchStrategy::IndentationFlexible => {
            collect_indentation_flexible_candidates(content, search)
        }
        EditMatchStrategy::BlockAnchor => collect_block_anchor_candidates(content, search),
    }
}

fn to_match_result(strategy: EditMatchStrategy, candidates: Vec<Candidate>) -> EditMatchResult {
    let candidate_count = candidates.len();
    let mut unique_values: Vec<String> = Vec::new();
    for candidate in candidates {
        if !unique_values.contains(&candidate.value) {
            unique_values.push(candidate.value);
        }
    }
    if unique_values.len() != 1 {
        return EditMatchResult::Ambiguous {
            strategy,
            candidate_count,
        };
    }

    EditMatchResult::Matched {
        actual_string: unique_values.remove(0),
        strategy,
        candidate_count,
    }
}

fn collect_exact_candidates(content: &str, search: &str) -> Vec<Candidate> {
    collect_substring_candidates(content, search)
}

fn collect_quote_normalized_candidates(content: &str, search: &str) -> Vec<Candidate> {
    collect_normalized_candidates(content, search, normalize_quotes)
}

fn collect_line_number_prefix_candidates(content: &str, search: &str) -> Vec<Candidate> {
    match strip_read_line_number_prefixes(search) {
        Some(stripped) if stripped != search => collect_substring_candidates(content, &stripped),
        _ => Vec::new(),
    }
}

fn collect_escape_normalized_candidates(content: &str, search: &str) -> Vec<Candidate> {
    let unescaped = unescape_visible_characters(search);
    if unescaped == search {
        return Vec::new();
    }
    collect_substring_candidates(content, &unescaped)
}

fn collect_unicode_escape_normalized_candidates(content: &str, search: &str) -> Vec<Candidate> {
    let unescaped = unescape_unicode_characters(search);
    if unescaped == search {
        return Vec::new();
    }

    // The Unicode escape fallback lets a `\uXXXX` in old_string match the real character in
    // the file. The real piece of the file is returned, so the replacement is written
    // against the real piece.
    collect_substring_candidates(content, &unescaped)
}

fn collect_line_trimmed_candidates(content: &str, search: &str) -> Vec<Candidate> {
    let content_lines: Vec<&str> = content.split('\n').collect();
    let search_lines = trim_trailing_empty_line(search.split('\n').collect());
    if search_lines.is_empty() || search_lines.len() > content_lines.len() {
        return Vec::new();
    }

    let mut candidates = Vec::new();
    for index in 0..=content_lines.len() - search_lines.len() {
        let block = &content_lines[index..index + search_lines.len()];
        if !block
            .iter()
            .zip(&search_lines)
            .all(|(line, wanted)| js_trim(line) == js_trim(wanted))
        {
            continue;
        }
        candidates.push(block_candidate(&content_lines, index, search_lines.len()));
    }
    candidates
}

fn collect_indentation_flexible_candidates(content: &str, search: &str) -> Vec<Candidate> {
    let content_lines: Vec<&str> = content.split('\n').collect();
    let search_lines = trim_trailing_empty_line(search.split('\n').collect());
    if search_lines.len() < 2 || search_lines.len() > content_lines.len() {
        return Vec::new();
    }

    let normalized_search = remove_common_indent(&search_lines);
    let mut candidates = Vec::new();
    for index in 0..=content_lines.len() - search_lines.len() {
        let block = &content_lines[index..index + search_lines.len()];
        if remove_common_indent(block) != normalized_search {
            continue;
        }
        candidates.push(block_candidate(&content_lines, index, search_lines.len()));
    }
    candidates
}

fn collect_block_anchor_candidates(content: &str, search: &str) -> Vec<Candidate> {
    let content_lines: Vec<&str> = content.split('\n').collect();
    let search_lines = trim_trailing_empty_line(search.split('\n').collect());
    if search_lines.len() < 3 || search_lines.len() > content_lines.len() {
        return Vec::new();
    }

    let first = js_trim(search_lines[0]);
    let last = js_trim(search_lines[search_lines.len() - 1]);
    let mut candidates = Vec::new();
    for index in 0..=content_lines.len() - search_lines.len() {
        let block = &content_lines[index..index + search_lines.len()];
        if js_trim(block[0]) != first {
            continue;
        }
        if js_trim(block[block.len() - 1]) != last {
            continue;
        }
        if average_middle_similarity(block, &search_lines) < BLOCK_ANCHOR_MIN_SIMILARITY {
            continue;
        }
        candidates.push(block_candidate(&content_lines, index, search_lines.len()));
    }
    candidates
}

/// Every place `search` stands in `content`, left to right without overlap.
fn collect_substring_candidates(content: &str, search: &str) -> Vec<Candidate> {
    if search.is_empty() {
        return Vec::new();
    }
    content
        .match_indices(search)
        .map(|_| Candidate {
            value: search.to_string(),
        })
        .collect()
}

/// Every place `search` stands in `content` when both are passed through `normalize`. The
/// normalisers map one character to one character, so a place in the normalised text is the
/// same place in the original, and the candidate is the original's text there.
fn collect_normalized_candidates(
    content: &str,
    search: &str,
    normalize: fn(&str) -> String,
) -> Vec<Candidate> {
    let original: Vec<char> = content.chars().collect();
    let normalized_content: Vec<char> = normalize(content).chars().collect();
    let normalized_search: Vec<char> = normalize(search).chars().collect();
    let width = normalized_search.len();

    if width == 0 {
        // JavaScript finds the empty string at every position, the end included: one empty
        // candidate per UTF-16 code unit of the content, plus one.
        let positions = content.encode_utf16().count() + 1;
        return vec![
            Candidate {
                value: String::new()
            };
            positions
        ];
    }

    let mut candidates = Vec::new();
    let mut position = 0usize;
    while position + width <= normalized_content.len() {
        if normalized_content[position..position + width] == normalized_search[..] {
            candidates.push(Candidate {
                value: original[position..position + width].iter().collect(),
            });
            position += width;
        } else {
            position += 1;
        }
    }
    candidates
}

/// Removes the `12: ` or `12<tab>` prefixes a Read result puts before every line. `None` when
/// a line has no such prefix.
pub fn strip_read_line_number_prefixes(search: &str) -> Option<String> {
    let mut stripped = Vec::new();
    for line in search.split('\n') {
        stripped.push(strip_one_prefix(line, ": ").or_else(|| strip_one_prefix(line, "\t"))?);
    }
    Some(stripped.join("\n"))
}

/// The rest of `line` after `digits + separator`, as `/^\d+<separator>(.*)$/` captures it: the
/// rest must hold no line terminator, since `.` does not match one.
fn strip_one_prefix<'a>(line: &'a str, separator: &str) -> Option<&'a str> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let rest = line[digits..].strip_prefix(separator)?;
    let has_terminator = rest
        .chars()
        .any(|c| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'));
    (!has_terminator).then_some(rest)
}

/// Turns the two-character escapes `\n \t \r \" \' \` \\ \$` into the characters they name.
fn unescape_visible_characters(search: &str) -> String {
    let mut out = String::with_capacity(search.len());
    let mut chars = search.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(token @ ('"' | '\'' | '`' | '\\' | '$')) => out.push(token),
            _ => {
                out.push(c);
                continue;
            }
        }
        chars.next();
    }
    out
}

/// Turns `\uXXXX` into the UTF-16 code unit it names; a doubled backslash stays as it is and
/// shields what follows. Two escapes that form a surrogate pair become one character.
fn unescape_unicode_characters(search: &str) -> String {
    let units: Vec<u16> = search.encode_utf16().collect();
    let backslash = u16::from(b'\\');
    let mut out: Vec<u16> = Vec::with_capacity(units.len());
    let mut index = 0usize;
    while index < units.len() {
        if units[index] == backslash && units.get(index + 1) == Some(&backslash) {
            out.extend_from_slice(&[backslash, backslash]);
            index += 2;
            continue;
        }
        if units[index] == backslash
            && units.get(index + 1) == Some(&u16::from(b'u'))
            && let Some(code) = hex_code_unit(units.get(index + 2..index + 6))
        {
            out.push(code);
            index += 6;
            continue;
        }
        out.push(units[index]);
        index += 1;
    }
    String::from_utf16_lossy(&out)
}

/// Four hexadecimal digits as a code unit.
fn hex_code_unit(digits: Option<&[u16]>) -> Option<u16> {
    let digits = digits?;
    let mut code = 0u16;
    for &unit in digits {
        let digit = char::from_u32(u32::from(unit))?.to_digit(16)?;
        code = code * 16 + digit as u16;
    }
    Some(code)
}

fn block_candidate(lines: &[&str], start_line: usize, line_count: usize) -> Candidate {
    Candidate {
        value: lines[start_line..start_line + line_count].join("\n"),
    }
}

fn trim_trailing_empty_line(mut lines: Vec<&str>) -> Vec<&str> {
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

fn remove_common_indent(lines: &[&str]) -> String {
    let indent_of = |line: &str| line.len() - line.trim_start_matches(['\t', ' ']).len();
    let min_indent = lines
        .iter()
        .filter(|line| !js_trim(line).is_empty())
        .map(|line| indent_of(line))
        .min();
    let Some(min_indent) = min_indent else {
        return lines.join("\n");
    };
    lines
        .iter()
        .map(|line| {
            if js_trim(line).is_empty() {
                *line
            } else {
                &line[min_indent..]
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn average_middle_similarity(actual: &[&str], expected: &[&str]) -> f64 {
    if actual.len() <= 2 {
        return 1.0;
    }
    let mut total = 0.0;
    let mut count = 0usize;
    for index in 1..actual.len() - 1 {
        total += line_similarity(js_trim(actual[index]), js_trim(expected[index]));
        count += 1;
    }
    if count == 0 {
        1.0
    } else {
        total / count as f64
    }
}

fn line_similarity(left: &str, right: &str) -> f64 {
    if left == right {
        return 1.0;
    }
    let left: Vec<u16> = left.encode_utf16().collect();
    let right: Vec<u16> = right.encode_utf16().collect();
    let max_length = left.len().max(right.len());
    if max_length == 0 {
        return 1.0;
    }
    1.0 - levenshtein(&left, &right) as f64 / max_length as f64
}

/// The edit distance of two strings, counted in UTF-16 code units as the original counts it.
fn levenshtein(left: &[u16], right: &[u16]) -> usize {
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0usize; right.len() + 1];
    for (left_index, left_unit) in left.iter().enumerate() {
        current[0] = left_index + 1;
        for (right_index, right_unit) in right.iter().enumerate() {
            let cost = usize::from(left_unit != right_unit);
            current[right_index + 1] = (previous[right_index + 1] + 1)
                .min(current[right_index] + 1)
                .min(previous[right_index] + cost);
        }
        previous.copy_from_slice(&current);
    }
    previous[right.len()]
}

fn normalize_quotes(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            LEFT_SINGLE_CURLY_QUOTE | RIGHT_SINGLE_CURLY_QUOTE => '\'',
            LEFT_DOUBLE_CURLY_QUOTE | RIGHT_DOUBLE_CURLY_QUOTE => '"',
            other => other,
        })
        .collect()
}

fn apply_curly_double_quotes(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    chars
        .iter()
        .enumerate()
        .map(|(index, &c)| {
            if c != '"' {
                c
            } else if is_opening_quote_context(&chars, index) {
                LEFT_DOUBLE_CURLY_QUOTE
            } else {
                RIGHT_DOUBLE_CURLY_QUOTE
            }
        })
        .collect()
}

fn apply_curly_single_quotes(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    chars
        .iter()
        .enumerate()
        .map(|(index, &c)| {
            if c != '\'' {
                return c;
            }
            let previous = index.checked_sub(1).map(|at| chars[at]);
            let next = chars.get(index + 1).copied();
            if is_letter(previous) && is_letter(next) {
                return RIGHT_SINGLE_CURLY_QUOTE;
            }
            if is_opening_quote_context(&chars, index) {
                LEFT_SINGLE_CURLY_QUOTE
            } else {
                RIGHT_SINGLE_CURLY_QUOTE
            }
        })
        .collect()
}

/// True at the start of the text and after white space, an opening bracket or a dash.
fn is_opening_quote_context(chars: &[char], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    matches!(
        chars[index - 1],
        ' ' | '\t' | '\n' | '\r' | '(' | '[' | '{' | '\u{2014}' | '\u{2013}'
    )
}

/// `/\p{L}/u`: a letter of any script.
fn is_letter(value: Option<char>) -> bool {
    static LETTER: OnceLock<JsRegex> = OnceLock::new();
    let Some(value) = value else {
        return false;
    };
    let letter =
        LETTER.get_or_init(|| JsRegex::new("\\p{L}", "u").expect("the letter pattern is valid"));
    letter.is_match(value.encode_utf8(&mut [0; 4]))
}

/// `String.prototype.trim`.
fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matched(
        actual_string: &str,
        strategy: EditMatchStrategy,
        candidate_count: usize,
    ) -> EditMatchResult {
        EditMatchResult::Matched {
            actual_string: actual_string.to_string(),
            strategy,
            candidate_count,
        }
    }

    #[test]
    fn exact_matches_win_and_count_every_place() {
        assert_eq!(
            find_edit_match("a b a b a", "a b", false),
            matched("a b", EditMatchStrategy::Exact, 2)
        );
        assert_eq!(
            find_edit_match("aaaa", "aa", true),
            matched("aa", EditMatchStrategy::Exact, 2)
        );
        assert_eq!(
            find_edit_match("abc", "x", false),
            EditMatchResult::NotFound
        );
    }

    #[test]
    fn curly_quotes_in_the_file_match_straight_quotes_in_the_search() {
        let content = "say \u{201c}hi\u{201d} and it\u{2019}s done";
        assert_eq!(
            find_edit_match(content, "\"hi\"", false),
            matched("\u{201c}hi\u{201d}", EditMatchStrategy::QuoteNormalized, 1)
        );
        assert_eq!(
            find_edit_match(content, "it's", false),
            matched("it\u{2019}s", EditMatchStrategy::QuoteNormalized, 1)
        );
        // Two places with different real text are ambiguous.
        assert_eq!(
            find_edit_match("\u{2018}a\u{2019} 'a\u{2019}", "'a'", false),
            EditMatchResult::Ambiguous {
                strategy: EditMatchStrategy::QuoteNormalized,
                candidate_count: 2
            }
        );
    }

    #[test]
    fn line_numbers_of_a_read_result_are_stripped() {
        assert_eq!(
            strip_read_line_number_prefixes("1: a\n22\tb"),
            Some("a\nb".to_string())
        );
        assert_eq!(strip_read_line_number_prefixes("1: a\nb"), None);
        assert_eq!(strip_read_line_number_prefixes("1:a"), None);
        // `.` does not match a carriage return, so a line that ends in one has no prefix.
        assert_eq!(strip_read_line_number_prefixes("1: a\r\n2: b"), None);
        assert_eq!(
            find_edit_match("fn a() {\n    b\n}", "1: fn a() {\n2:     b", false),
            matched(
                "fn a() {\n    b",
                EditMatchStrategy::LineNumberPrefixStripped,
                1
            )
        );
    }

    #[test]
    fn escapes_written_out_in_the_search_match_the_real_characters() {
        assert_eq!(
            unescape_visible_characters(r#"a\nb\t\"c\"\$"#),
            "a\nb\t\"c\"$"
        );
        // A doubled backslash is one backslash, and the letter after it stays a letter.
        assert_eq!(unescape_visible_characters(r"\\n"), r"\n");
        assert_eq!(unescape_visible_characters(r"\x\"), r"\x\");
        assert_eq!(
            find_edit_match("line one\nline two", r"one\nline", false),
            matched("one\nline", EditMatchStrategy::EscapeNormalized, 1)
        );
        assert_eq!(
            normalize_replacement_for_match(EditMatchStrategy::EscapeNormalized, r"x\ny"),
            "x\ny"
        );
        assert_eq!(
            normalize_replacement_for_match(EditMatchStrategy::Exact, r"x\ny"),
            r"x\ny"
        );
    }

    #[test]
    fn unicode_escapes_match_the_real_character_and_pairs_become_one() {
        assert_eq!(
            unescape_unicode_characters(concat!(r"caf\", "u00e9")),
            "caf\u{e9}"
        );
        // Two escapes that form a surrogate pair (U+10348, a Gothic letter) become one character.
        assert_eq!(
            unescape_unicode_characters(concat!(r"\", "ud800", r"\", "udf48")),
            "\u{10348}"
        );
        // A doubled backslash shields the escape.
        assert_eq!(unescape_unicode_characters(r"\\u00e9"), r"\\u00e9");
        assert_eq!(unescape_unicode_characters(r"\u00zz"), r"\u00zz");
        assert_eq!(
            find_edit_match("un caf\u{e9} noir", concat!(r"caf\", "u00e9"), false),
            matched("caf\u{e9}", EditMatchStrategy::UnicodeEscapeNormalized, 1)
        );
    }

    #[test]
    fn loose_matchers_find_blocks_and_are_skipped_for_replace_all() {
        let content = "fn main() {\n\tlet a = 1;\n\tlet b = 2;\n}\n";
        // Same lines with other leading and trailing white space.
        assert_eq!(
            find_edit_match(content, "let a = 1;  \n   let b = 2;", false),
            matched(
                "\tlet a = 1;\n\tlet b = 2;",
                EditMatchStrategy::LineTrimmed,
                1
            )
        );
        assert_eq!(
            find_edit_match(content, "let a = 1;  \n   let b = 2;", true),
            EditMatchResult::NotFound
        );
        // A trailing empty line of the search does not count.
        assert_eq!(
            find_edit_match(content, "  let a = 1;\n", false),
            matched("\tlet a = 1;", EditMatchStrategy::LineTrimmed, 1)
        );
    }

    #[test]
    fn a_block_is_found_by_its_first_and_last_line_when_the_middle_is_close() {
        let content = "start\n  the quick brown fox jumps\nend\n";
        assert_eq!(
            find_edit_match(content, "start\nthe quick brown fox jumped\nend", false),
            matched(
                "start\n  the quick brown fox jumps\nend",
                EditMatchStrategy::BlockAnchor,
                1
            )
        );
        // A middle that is too different (similarity under 0.8) is not a match.
        assert_eq!(
            find_edit_match(content, "start\nsomething else entirely\nend", false),
            EditMatchResult::NotFound
        );
    }

    #[test]
    fn similarity_counts_utf16_units() {
        let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(levenshtein(&units("kitten"), &units("sitting")), 3);
        assert_eq!(levenshtein(&units(""), &units("abc")), 3);
        assert_eq!(line_similarity("abcd", "abcf"), 0.75);
        assert_eq!(line_similarity("", ""), 1.0);
        assert_eq!(remove_common_indent(&["    a", "", "      b"]), "a\n\n  b");
    }

    #[test]
    fn an_empty_search_behaves_as_in_javascript() {
        // No exact candidate, then the quote matcher finds the empty string at every position.
        assert_eq!(
            find_edit_match("ab", "", false),
            matched("", EditMatchStrategy::QuoteNormalized, 3)
        );
    }

    #[test]
    fn the_replacement_takes_the_quote_style_of_the_file() {
        assert_eq!(preserve_quote_style("\"a\"", "\"a\"", "\"b\""), "\"b\"");
        assert_eq!(
            preserve_quote_style("\"a\"", "\u{201c}a\u{201d}", "say \"b\" (\"c\")"),
            "say \u{201c}b\u{201d} (\u{201c}c\u{201d})"
        );
        // An apostrophe between letters closes; one after a space opens.
        assert_eq!(
            preserve_quote_style("it's", "it\u{2019}s", "don't say 'no'"),
            "don\u{2019}t say \u{2018}no\u{2019}"
        );
        assert_eq!(
            preserve_quote_style("'a'", "\u{2018}a\u{2019}", "\u{2014}'x'"),
            "\u{2014}\u{2018}x\u{2019}"
        );
    }
}
