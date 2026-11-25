//! Port of `packages/model-option-map/src/tokenizer.ts`: the tokenizer of the restricted CEL
//! language.
//!
//! The TypeScript indexes the source by UTF-16 code unit, and the offsets in its tokens and
//! error messages are UTF-16 offsets. This port tokenizes the UTF-16 units of the source too,
//! so offsets and messages are identical for every input, including non-BMP characters (an
//! unsupported emoji is reported as its lone high surrogate, `"\ud83d"`). A string literal that
//! contains an unpaired surrogate (through a `\uD83D` escape) cannot be held in a Rust `String`;
//! the unpaired unit becomes U+FFFD, as everywhere in the port.

use crate::types::RestrictedCelError;

/// The kinds of token (`RestrictedCelTokenKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestrictedCelTokenKind {
    /// A name: a letter or `_` followed by letters, digits and `_`.
    Identifier,
    /// A single or double quoted string literal (the token value is the decoded string).
    String,
    /// A number literal (the token value is its source text).
    Number,
    /// An arithmetic, comparison or logical operator.
    Operator,
    /// One of `{ } [ ] ( ) , : ? .`.
    Punctuation,
    /// The end of the source (empty value, offset and end equal the source length).
    Eof,
}

impl RestrictedCelTokenKind {
    /// The lower-case name the TypeScript uses for the kind.
    pub fn as_str(self) -> &'static str {
        match self {
            RestrictedCelTokenKind::Identifier => "identifier",
            RestrictedCelTokenKind::String => "string",
            RestrictedCelTokenKind::Number => "number",
            RestrictedCelTokenKind::Operator => "operator",
            RestrictedCelTokenKind::Punctuation => "punctuation",
            RestrictedCelTokenKind::Eof => "eof",
        }
    }
}

/// One token with its source range in UTF-16 code units (`RestrictedCelToken`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictedCelToken {
    /// What the token is.
    pub kind: RestrictedCelTokenKind,
    /// The token text (the decoded contents for a string).
    pub value: String,
    /// The offset of the first unit of the token.
    pub offset: usize,
    /// The offset just past the token.
    pub end: usize,
}

const DOUBLE_OPERATORS: [&str; 6] = ["&&", "||", "==", "!=", "<=", ">="];
const SINGLE_OPERATORS: &str = "+-*/%!<>";
const PUNCTUATION: &str = "{}[](),:?.";

/// True for the code points the JavaScript `\s` class and `String.prototype.trim` accept: tab,
/// line feed, vertical tab, form feed, carriage return, space, U+00A0, U+1680, U+2000 to U+200A,
/// U+2028, U+2029, U+202F, U+205F, U+3000 and U+FEFF. (Rust's `char::is_whitespace` differs:
/// it includes U+0085 and excludes U+FEFF.)
pub(crate) fn is_js_whitespace(code: u32) -> bool {
    matches!(
        code,
        0x09..=0x0D
            | 0x20
            | 0xA0
            | 0x1680
            | 0x2000..=0x200A
            | 0x2028
            | 0x2029
            | 0x202F
            | 0x205F
            | 0x3000
            | 0xFEFF
    )
}

/// `JSON.stringify(text)` for a string: quotes, escapes `"` `\` and control characters.
pub(crate) fn json_quote(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

/// `JSON.stringify` of a string holding the one UTF-16 unit `unit`; a lone surrogate prints as
/// the lower-case `\udXXX` escape that well-formed `JSON.stringify` produces.
fn json_quote_unit(unit: u16) -> String {
    match char::from_u32(u32::from(unit)) {
        Some(character) => json_quote(character.encode_utf8(&mut [0; 4])),
        None => format!("\"\\u{unit:04x}\""),
    }
}

fn is_digit(unit: u16) -> bool {
    (0x30..=0x39).contains(&unit)
}

fn is_hex_digit(unit: u16) -> bool {
    is_digit(unit) || (0x41..=0x46).contains(&unit) || (0x61..=0x66).contains(&unit)
}

fn is_identifier_start(unit: u16) -> bool {
    (0x41..=0x5A).contains(&unit) || (0x61..=0x7A).contains(&unit) || unit == 0x5F
}

fn is_identifier_part(unit: u16) -> bool {
    is_identifier_start(unit) || is_digit(unit)
}

fn ascii_in(set: &str, unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| set.as_bytes().contains(&byte))
}

fn text_of(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// Splits `source` into tokens, ending with one `Eof` token.
pub fn tokenize_restricted_cel(
    source: &str,
) -> Result<Vec<RestrictedCelToken>, RestrictedCelError> {
    let units: Vec<u16> = source.encode_utf16().collect();
    let mut tokens: Vec<RestrictedCelToken> = Vec::new();
    let mut offset = 0;
    while offset < units.len() {
        let character = units[offset];
        if is_js_whitespace(u32::from(character)) {
            offset += 1;
            continue;
        }

        if character == 0x27 || character == 0x22 {
            let token = read_string(&units, offset, character)?;
            offset = token.end;
            tokens.push(token);
            continue;
        }

        if is_digit(character) {
            let token = read_number(&units, offset);
            offset = token.end;
            tokens.push(token);
            continue;
        }

        if is_identifier_start(character) {
            let end = read_while(&units, offset + 1, is_identifier_part);
            tokens.push(RestrictedCelToken {
                kind: RestrictedCelTokenKind::Identifier,
                value: text_of(&units[offset..end]),
                offset,
                end,
            });
            offset = end;
            continue;
        }

        if let Some(pair) = double_operator(&units, offset) {
            tokens.push(RestrictedCelToken {
                kind: RestrictedCelTokenKind::Operator,
                value: pair.to_owned(),
                offset,
                end: offset + 2,
            });
            offset += 2;
            continue;
        }
        if ascii_in(SINGLE_OPERATORS, character) {
            tokens.push(RestrictedCelToken {
                kind: RestrictedCelTokenKind::Operator,
                value: text_of(&units[offset..=offset]),
                offset,
                end: offset + 1,
            });
            offset += 1;
            continue;
        }
        if ascii_in(PUNCTUATION, character) {
            tokens.push(RestrictedCelToken {
                kind: RestrictedCelTokenKind::Punctuation,
                value: text_of(&units[offset..=offset]),
                offset,
                end: offset + 1,
            });
            offset += 1;
            continue;
        }
        return Err(RestrictedCelError::new(
            format!("unsupported token {}", json_quote_unit(character)),
            offset,
        ));
    }
    tokens.push(RestrictedCelToken {
        kind: RestrictedCelTokenKind::Eof,
        value: String::new(),
        offset: units.len(),
        end: units.len(),
    });
    Ok(tokens)
}

/// The two-character operator that starts at `offset`, if there is one.
fn double_operator(units: &[u16], offset: usize) -> Option<&'static str> {
    let first = *units.get(offset)?;
    let second = *units.get(offset + 1)?;
    DOUBLE_OPERATORS.iter().copied().find(|operator| {
        let bytes = operator.as_bytes();
        u16::from(bytes[0]) == first && u16::from(bytes[1]) == second
    })
}

/// Reads `(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?` starting at a digit.
fn read_number(units: &[u16], offset: usize) -> RestrictedCelToken {
    let mut end = offset;
    if units[end] == 0x30 {
        end += 1;
    } else {
        end = read_while(units, end, is_digit);
    }
    if units.get(end) == Some(&0x2E) && units.get(end + 1).is_some_and(|unit| is_digit(*unit)) {
        end = read_while(units, end + 1, is_digit);
    }
    if units
        .get(end)
        .is_some_and(|unit| *unit == 0x65 || *unit == 0x45)
    {
        let mut exponent = end + 1;
        if units
            .get(exponent)
            .is_some_and(|unit| *unit == 0x2B || *unit == 0x2D)
        {
            exponent += 1;
        }
        if units.get(exponent).is_some_and(|unit| is_digit(*unit)) {
            end = read_while(units, exponent, is_digit);
        }
    }
    RestrictedCelToken {
        kind: RestrictedCelTokenKind::Number,
        value: text_of(&units[offset..end]),
        offset,
        end,
    }
}

/// The decoded form of a one-character escape (`SIMPLE_ESCAPES`).
fn simple_escape(unit: u16) -> Option<u16> {
    match u8::try_from(unit).ok()? {
        b'\'' => Some(0x27),
        b'"' => Some(0x22),
        b'\\' => Some(0x5C),
        b'b' => Some(0x08),
        b'f' => Some(0x0C),
        b'n' => Some(0x0A),
        b'r' => Some(0x0D),
        b't' => Some(0x09),
        _ => None,
    }
}

fn read_string(
    units: &[u16],
    offset: usize,
    quote: u16,
) -> Result<RestrictedCelToken, RestrictedCelError> {
    let mut cursor = offset + 1;
    let mut value: Vec<u16> = Vec::new();
    while cursor < units.len() {
        let character = units[cursor];
        if character == quote {
            return Ok(RestrictedCelToken {
                kind: RestrictedCelTokenKind::String,
                value: text_of(&value),
                offset,
                end: cursor + 1,
            });
        }
        if character == 0x0A || character == 0x0D {
            return Err(RestrictedCelError::new(
                "unterminated string literal",
                offset,
            ));
        }
        if character != 0x5C {
            value.push(character);
            cursor += 1;
            continue;
        }

        let escape_offset = cursor;
        cursor += 1;
        let Some(&escaped) = units.get(cursor) else {
            return Err(RestrictedCelError::new(
                "unterminated string escape",
                escape_offset,
            ));
        };
        if let Some(decoded) = simple_escape(escaped) {
            value.push(decoded);
            cursor += 1;
            continue;
        }
        if escaped == 0x75 {
            let digits = units
                .get(cursor + 1..cursor + 5)
                .filter(|d| d.iter().all(|u| is_hex_digit(*u)));
            let Some(digits) = digits else {
                return Err(RestrictedCelError::new(
                    "invalid unicode escape",
                    escape_offset,
                ));
            };
            let code = digits.iter().fold(0_u16, |acc, unit| {
                // The digits were checked above, so the conversion always yields a value < 16.
                let digit = char::from_u32(u32::from(*unit))
                    .and_then(|c| c.to_digit(16))
                    .unwrap_or(0);
                (acc << 4) | digit as u16
            });
            value.push(code);
            cursor += 5;
            continue;
        }
        return Err(RestrictedCelError::new(
            format!("unsupported string escape \\{}", text_of(&[escaped])),
            escape_offset,
        ));
    }
    Err(RestrictedCelError::new(
        "unterminated string literal",
        offset,
    ))
}

fn read_while(units: &[u16], offset: usize, pattern: fn(u16) -> bool) -> usize {
    let mut cursor = offset;
    while cursor < units.len() && pattern(units[cursor]) {
        cursor += 1;
    }
    cursor
}

#[cfg(test)]
mod tests {
    use super::*;
    use RestrictedCelTokenKind::String as Str;
    use RestrictedCelTokenKind::{Eof, Identifier, Number, Operator, Punctuation};

    fn tokens(source: &str) -> Vec<(RestrictedCelTokenKind, String, usize, usize)> {
        tokenize_restricted_cel(source)
            .unwrap_or_else(|e| panic!("tokenize {source:?} failed: {e}"))
            .into_iter()
            .map(|t| (t.kind, t.value, t.offset, t.end))
            .collect()
    }

    fn error(source: &str) -> RestrictedCelError {
        match tokenize_restricted_cel(source) {
            Ok(tokens) => panic!("tokenize {source:?} succeeded: {tokens:?}"),
            Err(error) => error,
        }
    }

    fn entry(
        kind: RestrictedCelTokenKind,
        value: &str,
        offset: usize,
        end: usize,
    ) -> (RestrictedCelTokenKind, String, usize, usize) {
        (kind, value.to_owned(), offset, end)
    }

    #[test]
    fn tokenizes_supported_literals_and_operators_with_stable_offsets() {
        let all = tokens("value >= 10 ? {'ok': true} : null");
        assert_eq!(
            all[..4],
            [
                entry(Identifier, "value", 0, 5),
                entry(Operator, ">=", 6, 8),
                entry(Number, "10", 9, 11),
                entry(Punctuation, "?", 12, 13),
            ]
        );
        assert_eq!(all[5], entry(Str, "ok", 15, 19));
        assert_eq!(all.last(), Some(&entry(Eof, "", 33, 33)));
        assert_eq!(all.len(), 12);
    }

    #[test]
    fn splits_adjacent_operators_and_names_like_the_reference() {
        assert_eq!(
            tokens("a<=b!=c&&d||e")
                .iter()
                .map(|t| t.1.as_str())
                .collect::<Vec<_>>(),
            ["a", "<=", "b", "!=", "c", "&&", "d", "||", "e", ""]
        );
        assert_eq!(
            tokens("1.5e3+x_1"),
            [
                entry(Number, "1.5e3", 0, 5),
                entry(Operator, "+", 5, 6),
                entry(Identifier, "x_1", 6, 9),
                entry(Eof, "", 9, 9),
            ]
        );
        assert_eq!(
            tokens("!1-2*3/4%5")
                .iter()
                .filter(|t| t.0 == Operator)
                .map(|t| t.1.as_str())
                .collect::<Vec<_>>(),
            ["!", "-", "*", "/", "%"]
        );
        assert_eq!(
            tokens("[1,2]{3:4}(5)?.")
                .iter()
                .filter(|t| t.0 == Punctuation)
                .count(),
            10
        );
    }

    #[test]
    fn number_literals_follow_the_reference_grammar() {
        assert_eq!(
            tokens("007")[..3],
            [
                entry(Number, "0", 0, 1),
                entry(Number, "0", 1, 2),
                entry(Number, "7", 2, 3)
            ]
        );
        assert_eq!(
            tokens("0x10")[..2],
            [entry(Number, "0", 0, 1), entry(Identifier, "x10", 1, 4)]
        );
        assert_eq!(
            tokens("1e")[..2],
            [entry(Number, "1", 0, 1), entry(Identifier, "e", 1, 2)]
        );
        assert_eq!(
            tokens("1.")[..2],
            [entry(Number, "1", 0, 1), entry(Punctuation, ".", 1, 2)]
        );
        assert_eq!(
            tokens("1e+")[..3],
            [
                entry(Number, "1", 0, 1),
                entry(Identifier, "e", 1, 2),
                entry(Operator, "+", 2, 3)
            ]
        );
        assert_eq!(tokens("2.5E-10")[0], entry(Number, "2.5E-10", 0, 7));
        assert_eq!(
            tokens("1.e5")[..3],
            [
                entry(Number, "1", 0, 1),
                entry(Punctuation, ".", 1, 2),
                entry(Identifier, "e5", 2, 4)
            ]
        );
    }

    #[test]
    fn string_literals_decode_escapes() {
        let value = |source: &str| tokens(source)[0].1.clone();
        assert_eq!(value("'a\\nb'"), "a\nb");
        assert_eq!(value("'a\\tb\\rc\\bd\\fe'"), "a\tb\rc\u{8}d\u{c}e");
        assert_eq!(value("'it\\'s'"), "it's");
        assert_eq!(value("\"say \\\"hi\\\"\""), "say \"hi\"");
        assert_eq!(value("'back\\\\slash'"), "back\\slash");
        assert_eq!(value("'\\u0041\\u00e9'"), "A\u{e9}");
        assert_eq!(value("'\\uD83D\\uDE00'"), "\u{1F600}");
        assert_eq!(value("'\\uD83D'"), "\u{FFFD}");
        assert_eq!(tokens("'\u{1F600}' + 'x'")[1], entry(Operator, "+", 5, 6));
    }

    #[test]
    fn string_errors_carry_the_reference_offsets_and_messages() {
        let cases = [
            ("'\\u00'", "invalid unicode escape", 1),
            ("'\\u00zz'", "invalid unicode escape", 1),
            ("'\\x41'", "unsupported string escape \\x", 1),
            ("'\\q'", "unsupported string escape \\q", 1),
            ("'abc", "unterminated string literal", 0),
            ("'abc\\", "unterminated string escape", 4),
            ("'a\nb'", "unterminated string literal", 0),
            ("'a\rb'", "unterminated string literal", 0),
            ("\"", "unterminated string literal", 0),
            ("1 + 'abc", "unterminated string literal", 4),
        ];
        for (source, reason, offset) in cases {
            let e = error(source);
            assert_eq!(
                e.message,
                format!("{reason} at offset {offset}"),
                "source {source:?}"
            );
            assert_eq!(e.offset, offset, "source {source:?}");
        }
    }

    #[test]
    fn whitespace_is_the_javascript_set() {
        assert_eq!(tokens("\t\n\u{b}\u{c}\r 1")[0], entry(Number, "1", 6, 7));
        assert_eq!(tokens("\u{a0}1\u{a0}")[0], entry(Number, "1", 1, 2));
        assert_eq!(tokens("\u{feff}1")[0], entry(Number, "1", 1, 2));
        assert_eq!(tokens("1\u{2003}+\u{3000}2").len(), 4);
        assert_eq!(tokens("1\u{2028}2\u{2029}3").len(), 4);
        let e = error("\u{85}1");
        assert_eq!(e.message, "unsupported token \"\u{85}\" at offset 0");
        assert_eq!(tokens("   "), [entry(Eof, "", 3, 3)]);
        assert_eq!(tokens(""), [entry(Eof, "", 0, 0)]);
    }

    #[test]
    fn unsupported_tokens_are_reported_as_json_strings_of_one_utf16_unit() {
        let cases = [
            ("1 @ 2", "\"@\"", 2),
            ("1 & 2", "\"&\"", 2),
            ("1 | 2", "\"|\"", 2),
            ("1 = 2", "\"=\"", 2),
            ("\u{e9}", "\"\u{e9}\"", 0),
            ("\u{1F600}", "\"\\ud83d\"", 0),
            ("1 + \u{1F600}", "\"\\ud83d\"", 4),
            ("'\u{1F600}' @", "\"@\"", 5),
            ("\u{a0}\u{1F600}", "\"\\ud83d\"", 1),
            ("\\", "\"\\\\\"", 0),
            ("a\u{0}b", "\"\\u0000\"", 1),
        ];
        for (source, quoted, offset) in cases {
            let e = error(source);
            assert_eq!(
                e.message,
                format!("unsupported token {quoted} at offset {offset}"),
                "source {source:?}"
            );
        }
        assert_eq!(
            error("\u{1}").message,
            "unsupported token \"\\u0001\" at offset 0"
        );
        assert_eq!(
            error("\u{7f}").message,
            "unsupported token \"\u{7f}\" at offset 0"
        );
        assert_eq!(error("a\u{1F600}").offset, 1);
    }

    #[test]
    fn offsets_count_utf16_units() {
        let all = tokens("'\u{1F600}' + x");
        assert_eq!(all[0], entry(Str, "\u{1F600}", 0, 4));
        assert_eq!(all[2], entry(Identifier, "x", 7, 8));
        assert_eq!(all[3], entry(Eof, "", 8, 8));
    }

    #[test]
    fn token_kind_names_match_the_typescript() {
        assert_eq!(Identifier.as_str(), "identifier");
        assert_eq!(Str.as_str(), "string");
        assert_eq!(Number.as_str(), "number");
        assert_eq!(Operator.as_str(), "operator");
        assert_eq!(Punctuation.as_str(), "punctuation");
        assert_eq!(Eof.as_str(), "eof");
    }

    #[test]
    fn js_whitespace_differs_from_rust_whitespace_where_expected() {
        assert!(is_js_whitespace(0xFEFF));
        assert!(!is_js_whitespace(0x85));
        assert!(!is_js_whitespace(0x180E));
        assert!(!is_js_whitespace(0x200B));
        assert_eq!(json_quote("a\"b\n"), "\"a\\\"b\\n\"");
    }
}
