//! TOML: the port's replacement for the npm package `smol-toml` (1.6.1) as ZCodium uses it:
//! `parse` (terminal profile detection, importing Codex `config.toml` MCP servers) and
//! `stringify` (writing a Codex `config.toml`).
//!
//! Differences from `smol-toml`:
//! - Date and time values become strings in the form `smol-toml`'s `TomlDate.toISOString()`
//!   gives (`1979-05-27`, `07:32:00.000`, `1979-05-27T07:32:00.000Z`, local date-times without
//!   offset); `stringify` has no date type.
//! - `nan` and `inf` have no `serde_json::Value` and become `null`; an integral float such as
//!   `1.0` is an integer `Value` (JavaScript has one number type).
//! - `smol-toml` accepts a few malformed documents (`[[a]` with one closing bracket, `a = 1,`
//!   with a stray comma, an unpaired `\uD800` escape, a byte order mark is refused); this parser
//!   reports an error for all of them.
//! - Error messages carry the `Invalid TOML document: ...` prefix and the code block of the
//!   package; the inner wording is this port's own.
//! - Not ported: `stringify` options (`maxDepth` is fixed at 1000, `numbersAsFloat` is off),
//!   `TomlDate`, bigint integers (integers beyond +-(2^53-1) are an error, as in the package's
//!   default mode) and `extract`.

use std::fmt;

use serde_json::{Map, Number, Value};

use crate::yaml::{js_number_to_string, json_string};

/// A TOML syntax error, or a value `stringify` cannot write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TomlError {
    /// The full message (`Invalid TOML document: ...` plus the code block for a parse error).
    pub message: String,
    /// Line of the fault (1-based), 0 for a `stringify` error.
    pub line: usize,
    /// Column of the fault (1-based), 0 for a `stringify` error.
    pub column: usize,
}

impl fmt::Display for TomlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TomlError {}

// ---------------------------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TableState {
    /// Created only as the parent of a header or of a dotted key.
    Implicit,
    /// Defined by its own `[header]`.
    Header,
    /// Created by a dotted key inside another table's body.
    Dotted,
    /// An inline table (closed for further changes).
    Inline,
}

#[derive(Debug)]
struct Table {
    entries: Vec<(String, Node)>,
    state: TableState,
}

#[derive(Debug)]
struct ArrayNode {
    items: Vec<Node>,
    /// Built by `[[header]]`, so more elements may be appended.
    dynamic: bool,
}

#[derive(Debug)]
enum Node {
    Table(Table),
    Array(ArrayNode),
    Scalar(Value),
}

impl Table {
    fn new(state: TableState) -> Table {
        Table {
            entries: Vec::new(),
            state,
        }
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.entries.iter().position(|(k, _)| k == key)
    }
}

impl Node {
    fn into_value(self) -> Value {
        match self {
            Node::Scalar(v) => v,
            Node::Array(a) => Value::Array(a.items.into_iter().map(Node::into_value).collect()),
            Node::Table(t) => {
                let mut map = Map::new();
                for (k, v) in t.entries {
                    map.insert(k, v.into_value());
                }
                Value::Object(map)
            }
        }
    }
}

struct Parser<'a> {
    src: &'a str,
    b: &'a [u8],
    i: usize,
}

type Res<T> = Result<T, (usize, String)>;

fn fail<T>(at: usize, message: &str) -> Res<T> {
    Err((at, message.to_string()))
}

fn is_bare_key_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn at(&self, k: usize) -> Option<u8> {
        self.b.get(k).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.i += 1;
        }
    }

    fn at_newline(&self) -> bool {
        matches!(self.peek(), Some(b'\n'))
            || (self.peek() == Some(b'\r') && self.at(self.i + 1) == Some(b'\n'))
    }

    fn skip_newline(&mut self) {
        if self.peek() == Some(b'\r') {
            self.i += 1;
        }
        if self.peek() == Some(b'\n') {
            self.i += 1;
        }
    }

    /// Skips a comment (`# ...`) up to the end of the line.
    fn skip_comment(&mut self) -> Res<()> {
        if self.peek() == Some(b'#') {
            while let Some(c) = self.peek() {
                if c == b'\n' || (c == b'\r' && self.at(self.i + 1) == Some(b'\n')) {
                    break;
                }
                if (c < 0x20 && c != b'\t') || c == 0x7f {
                    return fail(self.i, "control characters are not allowed in comments");
                }
                self.i += 1;
            }
        }
        Ok(())
    }

    /// Skips white space, comments and line breaks (between top-level statements, and inside
    /// arrays and inline tables).
    fn skip_void(&mut self) -> Res<()> {
        loop {
            self.skip_ws();
            self.skip_comment()?;
            if self.at_newline() {
                self.skip_newline();
            } else {
                return Ok(());
            }
        }
    }

    /// After a statement: only white space and a comment may remain on the line.
    fn expect_end_of_line(&mut self) -> Res<()> {
        self.skip_ws();
        self.skip_comment()?;
        if self.peek().is_none() {
            return Ok(());
        }
        if self.at_newline() {
            self.skip_newline();
            return Ok(());
        }
        fail(
            self.i,
            "each key-value declaration must be followed by an end-of-line",
        )
    }

    fn parse_key_part(&mut self) -> Res<String> {
        match self.peek() {
            Some(b'"') => self.parse_basic_string(false),
            Some(b'\'') => self.parse_literal_string(false),
            Some(c) if is_bare_key_char(c) => {
                let start = self.i;
                while self.peek().is_some_and(is_bare_key_char) {
                    self.i += 1;
                }
                Ok(self.src[start..self.i].to_string())
            }
            _ => fail(
                self.i,
                "only letter, numbers, dashes and underscores are allowed in keys",
            ),
        }
    }

    fn parse_key(&mut self) -> Res<Vec<String>> {
        let mut parts = Vec::new();
        loop {
            self.skip_ws();
            parts.push(self.parse_key_part()?);
            self.skip_ws();
            if self.peek() == Some(b'.') {
                self.i += 1;
            } else {
                return Ok(parts);
            }
        }
    }

    // ----- strings -----

    fn check_char(&self, at: usize, c: u8) -> Res<()> {
        if (c < 0x20 && c != b'\t' && c != b'\n' && c != b'\r') || c == 0x7f {
            return fail(at, "control characters are not allowed in strings");
        }
        Ok(())
    }

    fn parse_literal_string(&mut self, allow_multi: bool) -> Res<String> {
        let start = self.i;
        if allow_multi && self.src[self.i..].starts_with("'''") {
            self.i += 3;
            if self.at_newline() {
                self.skip_newline();
            }
            let body_start = self.i;
            loop {
                match self.peek() {
                    None => return fail(start, "unterminated multi-line string"),
                    Some(b'\'') if self.src[self.i..].starts_with("'''") => {
                        let mut end = self.i + 3;
                        while self.at(end) == Some(b'\'') && end - self.i < 5 {
                            end += 1;
                        }
                        let quotes = end - self.i - 3;
                        let text = self.src[body_start..self.i + quotes].replace("\r\n", "\n");
                        self.i = end;
                        return Ok(text);
                    }
                    Some(c) => {
                        self.check_char(self.i, c)?;
                        self.i += 1;
                    }
                }
            }
        }
        self.i += 1;
        let body_start = self.i;
        loop {
            match self.peek() {
                None | Some(b'\n') | Some(b'\r') => return fail(start, "unterminated string"),
                Some(b'\'') => {
                    let text = self.src[body_start..self.i].to_string();
                    self.i += 1;
                    return Ok(text);
                }
                Some(c) => {
                    self.check_char(self.i, c)?;
                    self.i += 1;
                }
            }
        }
    }

    fn parse_escape(&mut self, out: &mut String) -> Res<()> {
        let at = self.i;
        self.i += 1;
        let Some(c) = self.peek() else {
            return fail(at, "unterminated string");
        };
        self.i += 1;
        let hex = |p: &mut Parser<'_>, digits: usize| -> Res<char> {
            let text = p
                .src
                .get(p.i..p.i + digits)
                .filter(|t| t.bytes().all(|b| b.is_ascii_hexdigit()));
            let Some(text) = text else {
                return fail(at, "invalid unicode escape");
            };
            p.i += digits;
            u32::from_str_radix(text, 16)
                .ok()
                .and_then(char::from_u32)
                .map_or_else(|| fail(at, "invalid unicode escape"), Ok)
        };
        match c {
            b'b' => out.push('\u{8}'),
            b't' => out.push('\t'),
            b'n' => out.push('\n'),
            b'f' => out.push('\u{c}'),
            b'r' => out.push('\r'),
            b'e' => out.push('\u{1b}'),
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'x' => out.push(hex(self, 2)?),
            b'u' => out.push(hex(self, 4)?),
            b'U' => out.push(hex(self, 8)?),
            _ => return fail(at, "unrecognized escape sequence"),
        }
        Ok(())
    }

    fn parse_basic_string(&mut self, allow_multi: bool) -> Res<String> {
        let start = self.i;
        let mut out = String::new();
        if allow_multi && self.src[self.i..].starts_with("\"\"\"") {
            self.i += 3;
            if self.at_newline() {
                self.skip_newline();
            }
            loop {
                match self.peek() {
                    None => return fail(start, "unterminated multi-line string"),
                    Some(b'"') if self.src[self.i..].starts_with("\"\"\"") => {
                        let mut quotes = 0;
                        while self.at(self.i + 3 + quotes) == Some(b'"') && quotes < 2 {
                            quotes += 1;
                        }
                        out.push_str(&"\"".repeat(quotes));
                        self.i += 3 + quotes;
                        return Ok(out);
                    }
                    Some(b'\\') => {
                        // A backslash before a line break trims all white space up to the next token.
                        let mut look = self.i + 1;
                        while matches!(self.at(look), Some(b' ' | b'\t')) {
                            look += 1;
                        }
                        let break_at = match (self.at(look), self.at(look + 1)) {
                            (Some(b'\n'), _) => Some(look + 1),
                            (Some(b'\r'), Some(b'\n')) => Some(look + 2),
                            _ => None,
                        };
                        if let Some(mut next) = break_at {
                            while matches!(self.at(next), Some(b' ' | b'\t' | b'\n'))
                                || (self.at(next) == Some(b'\r')
                                    && self.at(next + 1) == Some(b'\n'))
                            {
                                next += if self.at(next) == Some(b'\r') { 2 } else { 1 };
                            }
                            self.i = next;
                        } else {
                            self.parse_escape(&mut out)?;
                        }
                    }
                    Some(b'\r') if self.at(self.i + 1) == Some(b'\n') => {
                        out.push('\n');
                        self.i += 2;
                    }
                    Some(c) => {
                        self.check_char(self.i, c)?;
                        let len = self.src[self.i..].chars().next().map_or(1, char::len_utf8);
                        out.push_str(&self.src[self.i..self.i + len]);
                        self.i += len;
                    }
                }
            }
        }
        self.i += 1;
        loop {
            match self.peek() {
                None | Some(b'\n') | Some(b'\r') => return fail(start, "unterminated string"),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => self.parse_escape(&mut out)?,
                Some(c) => {
                    self.check_char(self.i, c)?;
                    let len = self.src[self.i..].chars().next().map_or(1, char::len_utf8);
                    out.push_str(&self.src[self.i..self.i + len]);
                    self.i += len;
                }
            }
        }
    }

    // ----- scalars -----

    /// The text of a bare value token: up to a delimiter.
    fn token(&mut self) -> &'a str {
        let start = self.i;
        while let Some(c) = self.peek() {
            if matches!(c, b',' | b']' | b'}' | b'#' | b'\n' | b'\r' | b'=') {
                break;
            }
            if c == b' ' || c == b'\t' {
                // A date and a time may be separated by one space.
                let looks_like_date = self.src[start..self.i].len() == 10
                    && self.src[start..self.i]
                        .bytes()
                        .filter(|&b| b == b'-')
                        .count()
                        == 2
                    && self.at(self.i + 1).is_some_and(|d| d.is_ascii_digit());
                if !looks_like_date {
                    break;
                }
            }
            self.i += 1;
        }
        &self.src[start..self.i]
    }

    fn parse_number_or_date(&mut self) -> Res<Value> {
        let at = self.i;
        let token = self.token();
        if let Some(date) = normalise_datetime(token) {
            return date.map(Value::String).map_err(|m| (at, m));
        }
        match parse_number(token) {
            Some(Ok(v)) => Ok(v),
            Some(Err(m)) => fail(at, &m),
            None => fail(at, "invalid value"),
        }
    }

    fn parse_value(&mut self) -> Res<Node> {
        match self.peek() {
            None => fail(self.i, "expected value, found end of input"),
            Some(b'"') => Ok(Node::Scalar(Value::String(self.parse_basic_string(true)?))),
            Some(b'\'') => Ok(Node::Scalar(Value::String(
                self.parse_literal_string(true)?,
            ))),
            Some(b'[') => self.parse_array(),
            Some(b'{') => self.parse_inline_table(),
            Some(b',') => fail(self.i, "expected value, found comma"),
            Some(b'\n' | b'\r') => fail(self.i, "expected value, found end of line"),
            Some(_) => {
                let at = self.i;
                let rest = &self.src[at..];
                for (word, value) in [("true", true), ("false", false)] {
                    if let Some(after) = rest.strip_prefix(word)
                        && after.bytes().next().is_none_or(|c| {
                            matches!(c, b' ' | b'\t' | b',' | b']' | b'}' | b'#' | b'\n' | b'\r')
                        })
                    {
                        self.i += word.len();
                        return Ok(Node::Scalar(Value::Bool(value)));
                    }
                }
                Ok(Node::Scalar(self.parse_number_or_date()?))
            }
        }
    }

    fn parse_array(&mut self) -> Res<Node> {
        self.i += 1;
        let mut items = Vec::new();
        loop {
            self.skip_void()?;
            match self.peek() {
                None => return fail(self.i, "unterminated array"),
                Some(b']') => {
                    self.i += 1;
                    return Ok(Node::Array(ArrayNode {
                        items,
                        dynamic: false,
                    }));
                }
                _ => {}
            }
            items.push(self.parse_value()?);
            self.skip_void()?;
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b']') => {}
                None => return fail(self.i, "unterminated array"),
                Some(_) => return fail(self.i, "expected comma or end of array"),
            }
        }
    }

    fn parse_inline_table(&mut self) -> Res<Node> {
        self.i += 1;
        let mut table = Table::new(TableState::Inline);
        loop {
            self.skip_void()?;
            match self.peek() {
                None => return fail(self.i, "unterminated inline table"),
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Node::Table(table));
                }
                _ => {}
            }
            let key_at = self.i;
            let key = self.parse_key()?;
            self.skip_ws();
            if self.peek() != Some(b'=') {
                return fail(self.i, "expected '=' after the key");
            }
            self.i += 1;
            self.skip_ws();
            let value = self.parse_value()?;
            insert_dotted(&mut table, &key, value).map_err(|m| (key_at, m))?;
            self.skip_void()?;
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => {}
                None => return fail(self.i, "unterminated inline table"),
                Some(_) => return fail(self.i, "expected comma or end of inline table"),
            }
        }
    }
}

/// `+1_000`, `0x1F`, `1.5e3`, `inf`, `nan` and the like. `None`: not a number.
fn parse_number(token: &str) -> Option<Result<Value, String>> {
    let (sign, body) = match token.as_bytes().first()? {
        b'+' => (1.0, &token[1..]),
        b'-' => (-1.0, &token[1..]),
        _ => (1.0, token),
    };
    let signed = token.starts_with(['+', '-']);
    if matches!(body, "inf" | "nan") {
        return Some(Ok(Value::Null));
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = body.strip_prefix(prefix) {
            if signed {
                return None;
            }
            let clean = strip_underscores(digits, radix)?;
            let value = i128::from_str_radix(&clean, radix).ok()?;
            return Some(fit_integer(value));
        }
    }
    if !body.as_bytes().first()?.is_ascii_digit() {
        return None;
    }
    let is_float = body.contains(['.', 'e', 'E']);
    if !is_float {
        let clean = strip_underscores(body, 10)?;
        if clean.len() > 1 && clean.starts_with('0') {
            return Some(Err("leading zeroes are not allowed".to_string()));
        }
        let value: i128 = clean.parse().ok()?;
        return Some(fit_integer(if sign < 0.0 { -value } else { value }));
    }
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (body, None),
    };
    let (int_part, frac_part) = match mantissa.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (mantissa, None),
    };
    let int_clean = strip_underscores(int_part, 10)?;
    if int_clean.len() > 1 && int_clean.starts_with('0') {
        return Some(Err("leading zeroes are not allowed".to_string()));
    }
    let mut text = int_clean;
    if let Some(frac) = frac_part {
        text.push('.');
        text.push_str(&strip_underscores(frac, 10)?);
    }
    if let Some(exp) = exponent {
        let exp_digits = exp.strip_prefix(['+', '-']).unwrap_or(exp);
        let clean = strip_underscores(exp_digits, 10)?;
        text.push('e');
        if exp.starts_with('-') {
            text.push('-');
        }
        text.push_str(&clean);
    }
    let value: f64 = text.parse().ok()?;
    Some(Ok(float_value(sign * value)))
}

/// Removes `_` that sit between digits; `None` for a misplaced one or no digits at all.
fn strip_underscores(text: &str, radix: u32) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            let before = i > 0 && chars[i - 1].is_digit(radix);
            let after = chars.get(i + 1).is_some_and(|n| n.is_digit(radix));
            if !(before && after) {
                return None;
            }
        } else if c.is_digit(radix) {
            out.push(c);
        } else {
            return None;
        }
    }
    Some(out)
}

fn fit_integer(value: i128) -> Result<Value, String> {
    const SAFE: i128 = 9_007_199_254_740_991;
    if !(-SAFE..=SAFE).contains(&value) {
        return Err("integer value cannot be represented losslessly".to_string());
    }
    Ok(Value::Number(Number::from(value as i64)))
}

fn float_value(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() <= 9_007_199_254_740_992.0 && !(x == 0.0 && x.is_sign_negative())
    {
        return Value::Number(Number::from(x as i64));
    }
    Number::from_f64(x).map_or(Value::Null, Value::Number)
}

/// A date, time or date-time as `TomlDate.toISOString()` prints it. `None`: not a date.
fn normalise_datetime(token: &str) -> Option<Result<String, String>> {
    let b = token.as_bytes();
    let digits = |s: &[u8]| !s.is_empty() && s.iter().all(u8::is_ascii_digit);
    let looks_date = b.len() >= 10
        && digits(&b[0..4])
        && b[4] == b'-'
        && digits(&b[5..7])
        && b[7] == b'-'
        && digits(&b[8..10]);
    let looks_time = b.len() >= 5 && digits(&b[0..2]) && b[2] == b':';
    if !looks_date && !looks_time {
        return None;
    }
    let invalid = || Some(Err("invalid date or time".to_string()));
    let (date_part, time_part) = if looks_date {
        let rest = &token[10..];
        if rest.is_empty() {
            (Some(&token[..10]), None)
        } else if rest.starts_with(['T', 't', ' ']) {
            (Some(&token[..10]), Some(&rest[1..]))
        } else {
            return invalid();
        }
    } else {
        (None, Some(token))
    };
    if let Some(date) = date_part {
        let year: i64 = date[0..4].parse().ok()?;
        let month: u32 = date[5..7].parse().ok()?;
        let day: u32 = date[8..10].parse().ok()?;
        if !(1..=12).contains(&month) || day < 1 || day > crate::tz::days_in_month(year, month) {
            return invalid();
        }
    }
    let Some(time) = time_part else {
        return Some(Ok(date_part.unwrap_or_default().to_string()));
    };
    let (clock, offset) = match time.find(['Z', 'z', '+', '-']) {
        Some(at) if date_part.is_some() => (&time[..at], &time[at..]),
        _ => (time, ""),
    };
    let tb = clock.as_bytes();
    if tb.len() < 5 || !digits(&tb[0..2]) || tb[2] != b':' || !digits(&tb[3..5]) {
        return invalid();
    }
    let hour: u32 = clock[0..2].parse().ok()?;
    let minute: u32 = clock[3..5].parse().ok()?;
    let mut second = 0u32;
    let mut millis = String::from("000");
    if tb.len() > 5 {
        if tb[5] != b':' || tb.len() < 8 || !digits(&tb[6..8]) {
            return invalid();
        }
        second = clock[6..8].parse().ok()?;
        if tb.len() > 8 {
            if tb[8] != b'.' || !digits(&tb[9..]) {
                return invalid();
            }
            millis = format!("{:0<3}", &clock[9..]).chars().take(3).collect();
        }
    }
    if hour > 23 || minute > 59 || second > 60 {
        return invalid();
    }
    let offset = if offset.eq_ignore_ascii_case("z") {
        "Z"
    } else {
        offset
    };
    if !offset.is_empty() && offset != "Z" {
        let ob = offset.as_bytes();
        if ob.len() != 6 || ob[3] != b':' || !digits(&ob[1..3]) || !digits(&ob[4..6]) {
            return invalid();
        }
    }
    let clock_text = format!("{hour:02}:{minute:02}:{second:02}.{millis}");
    Some(Ok(match date_part {
        Some(date) => format!("{date}T{clock_text}{offset}"),
        None => clock_text,
    }))
}

/// Inserts `value` under the dotted key `keys` of `table` (a key/value line or an inline table
/// entry).
fn insert_dotted(table: &mut Table, keys: &[String], value: Node) -> Result<(), String> {
    let (last, parents) = match keys.split_last() {
        Some(split) => split,
        None => return Err("empty key".to_string()),
    };
    let mut current = table;
    for key in parents {
        let index = match current.position(key) {
            Some(i) => i,
            None => {
                current
                    .entries
                    .push((key.clone(), Node::Table(Table::new(TableState::Dotted))));
                current.entries.len() - 1
            }
        };
        match &mut current.entries[index].1 {
            Node::Table(t) if t.state == TableState::Dotted => {
                current = t;
            }
            _ => return Err("trying to redefine an already defined table or value".to_string()),
        }
    }
    if current.position(last).is_some() {
        return Err("trying to redefine an already defined table or value".to_string());
    }
    current.entries.push((last.clone(), value));
    Ok(())
}

/// Walks to the table a header or key/value line refers to (the last element of an array of
/// tables on the way), creating implicit tables.
fn descend<'t>(
    root: &'t mut Table,
    path: &[String],
    create: bool,
) -> Result<&'t mut Table, String> {
    let mut current = root;
    for key in path {
        let index = match current.position(key) {
            Some(i) => i,
            None if create => {
                current
                    .entries
                    .push((key.clone(), Node::Table(Table::new(TableState::Implicit))));
                current.entries.len() - 1
            }
            None => return Err("trying to redefine an already defined table or value".to_string()),
        };
        current = match &mut current.entries[index].1 {
            Node::Table(t) if t.state != TableState::Inline => t,
            Node::Array(a) if a.dynamic => match a.items.last_mut() {
                Some(Node::Table(t)) => t,
                _ => return Err("trying to redefine an already defined table or value".to_string()),
            },
            _ => return Err("trying to redefine an already defined table or value".to_string()),
        };
    }
    Ok(current)
}

fn line_col(text: &str, ptr: usize) -> (usize, usize) {
    let upto = &text[..ptr.min(text.len())];
    let line = upto.matches('\n').count() + 1;
    let column = upto
        .rsplit('\n')
        .next()
        .map_or(0, |l| l.trim_end_matches('\r').chars().count())
        + 1;
    (line, column)
}

fn code_block(text: &str, line: usize, column: usize) -> String {
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let number_len = ((line + 1) as f64).log10() as usize + 1;
    let mut block = String::new();
    for i in line.saturating_sub(1)..=line + 1 {
        let Some(l) = i.checked_sub(1).and_then(|n| lines.get(n)) else {
            continue;
        };
        if l.is_empty() {
            continue;
        }
        block.push_str(&format!("{i:<number_len$}:  {l}\n"));
        if i == line {
            block.push_str(&format!("{}^\n", " ".repeat(number_len + column + 2)));
        }
    }
    block
}

fn make_error(text: &str, ptr: usize, message: &str) -> TomlError {
    let (line, column) = line_col(text, ptr);
    TomlError {
        message: format!(
            "Invalid TOML document: {message}\n\n{}",
            code_block(text, line, column)
        ),
        line,
        column,
    }
}

fn parse_document(p: &mut Parser<'_>) -> Res<Table> {
    let mut root = Table::new(TableState::Header);
    let mut current: Vec<String> = Vec::new();
    loop {
        p.skip_void()?;
        let Some(c) = p.peek() else { return Ok(root) };
        if c == b'[' {
            let header_at = p.i;
            let is_array = p.at(p.i + 1) == Some(b'[');
            p.i += if is_array { 2 } else { 1 };
            let path = p.parse_key()?;
            p.skip_ws();
            let closer = if is_array { "]]" } else { "]" };
            if !p.src[p.i..].starts_with(closer) {
                return fail(p.i, "expected the end of the table header");
            }
            p.i += closer.len();
            p.expect_end_of_line()?;
            let (last, parents) = path
                .split_last()
                .ok_or((header_at, "empty table name".to_string()))?;
            let parent = descend(&mut root, parents, true).map_err(|m| (header_at, m))?;
            if is_array {
                match parent.position(last) {
                    None => parent.entries.push((
                        last.clone(),
                        Node::Array(ArrayNode {
                            items: vec![Node::Table(Table::new(TableState::Header))],
                            dynamic: true,
                        }),
                    )),
                    Some(i) => match &mut parent.entries[i].1 {
                        Node::Array(a) if a.dynamic => {
                            a.items.push(Node::Table(Table::new(TableState::Header)))
                        }
                        _ => {
                            return fail(
                                header_at,
                                "trying to redefine an already defined table or value",
                            );
                        }
                    },
                }
            } else {
                match parent.position(last) {
                    None => parent
                        .entries
                        .push((last.clone(), Node::Table(Table::new(TableState::Header)))),
                    Some(i) => match &mut parent.entries[i].1 {
                        Node::Table(t) if t.state == TableState::Implicit => {
                            t.state = TableState::Header
                        }
                        _ => {
                            return fail(
                                header_at,
                                "trying to redefine an already defined table or value",
                            );
                        }
                    },
                }
            }
            current = path;
            continue;
        }
        let key_at = p.i;
        let key = p.parse_key()?;
        p.skip_ws();
        if p.peek() != Some(b'=') {
            return fail(p.i, "expected '=' after the key");
        }
        p.i += 1;
        p.skip_ws();
        let value = p.parse_value()?;
        p.expect_end_of_line()?;
        let table = descend(&mut root, &current, false).map_err(|m| (key_at, m))?;
        insert_dotted(table, &key, value).map_err(|m| (key_at, m))?;
    }
}

/// Parses a TOML document into a JSON value (`smol-toml`'s `parse`).
pub fn parse(text: &str) -> Result<Value, TomlError> {
    let mut parser = Parser {
        src: text,
        b: text.as_bytes(),
        i: 0,
    };
    match parse_document(&mut parser) {
        Ok(table) => Ok(Node::Table(table).into_value()),
        Err((at, message)) => Err(make_error(text, at, &message)),
    }
}

// ---------------------------------------------------------------------------------------------
// Stringify
// ---------------------------------------------------------------------------------------------

const MAX_DEPTH: usize = 1000;

fn stringify_error<T>(message: &str) -> Result<T, TomlError> {
    Err(TomlError {
        message: message.to_string(),
        line: 0,
        column: 0,
    })
}

fn is_bare_key(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(is_bare_key_char)
}

fn format_key(key: &str) -> String {
    if is_bare_key(key) {
        key.to_string()
    } else {
        format_string(key)
    }
}

fn format_string(text: &str) -> String {
    json_string(text).replace('\u{7f}', "\\u007f")
}

fn is_array_of_tables(items: &[Value]) -> bool {
    !items.is_empty() && items.iter().all(Value::is_object)
}

fn stringify_value(value: &Value, depth: usize) -> Result<String, TomlError> {
    if depth == 0 {
        return stringify_error("Could not stringify the object: maximum object depth exceeded");
    }
    Ok(match value {
        Value::Number(n) => n.as_i64().map_or_else(
            || js_number_to_string(n.as_f64().unwrap_or(0.0)),
            |whole| whole.to_string(),
        ),
        Value::Bool(b) => b.to_string(),
        Value::String(s) => format_string(s),
        Value::Object(map) => stringify_inline_table(map, depth)?,
        Value::Array(items) => stringify_array(items, depth)?,
        Value::Null => return stringify_error("inline tables and arrays cannot contain null"),
    })
}

fn stringify_inline_table(map: &Map<String, Value>, depth: usize) -> Result<String, TomlError> {
    if map.is_empty() {
        return Ok("{}".to_string());
    }
    let mut out = String::from("{ ");
    for (i, (key, value)) in map.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&format_key(key));
        out.push_str(" = ");
        out.push_str(&stringify_value(value, depth - 1)?);
    }
    out.push_str(" }");
    Ok(out)
}

fn stringify_array(items: &[Value], depth: usize) -> Result<String, TomlError> {
    if items.is_empty() {
        return Ok("[]".to_string());
    }
    let mut out = String::from("[ ");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        if item.is_null() {
            return stringify_error("arrays cannot contain null or undefined values");
        }
        out.push_str(&stringify_value(item, depth - 1)?);
    }
    out.push_str(" ]");
    Ok(out)
}

fn stringify_array_table(items: &[Value], key: &str, depth: usize) -> Result<String, TomlError> {
    if depth == 0 {
        return stringify_error("Could not stringify the object: maximum object depth exceeded");
    }
    let mut out = String::new();
    for item in items {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("[[{key}]]\n"));
        if let Value::Object(map) = item {
            out.push_str(&stringify_table(None, map, key, depth)?);
        }
    }
    Ok(out)
}

fn stringify_table(
    table_key: Option<&str>,
    map: &Map<String, Value>,
    prefix: &str,
    depth: usize,
) -> Result<String, TomlError> {
    if depth == 0 {
        return stringify_error("Could not stringify the object: maximum object depth exceeded");
    }
    let mut preamble = String::new();
    let mut tables = String::new();
    for (k, value) in map {
        if value.is_null() {
            continue;
        }
        let key = format_key(k);
        let full = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            Value::Array(items) if is_array_of_tables(items) => {
                if !tables.is_empty() {
                    tables.push('\n');
                }
                tables.push_str(&stringify_array_table(items, &full, depth - 1)?);
            }
            Value::Object(inner) => {
                if !tables.is_empty() {
                    tables.push('\n');
                }
                tables.push_str(&stringify_table(Some(&full), inner, &full, depth - 1)?);
            }
            other => {
                preamble.push_str(&key);
                preamble.push_str(" = ");
                preamble.push_str(&stringify_value(other, depth)?);
                preamble.push('\n');
            }
        }
    }
    if let Some(table_key) = table_key
        && (!preamble.is_empty() || tables.is_empty())
    {
        preamble = if preamble.is_empty() {
            format!("[{table_key}]")
        } else {
            format!("[{table_key}]\n{preamble}")
        };
    }
    Ok(if !preamble.is_empty() && !tables.is_empty() {
        format!("{preamble}\n{tables}")
    } else if !preamble.is_empty() {
        preamble
    } else {
        tables
    })
}

/// Serialises a JSON object as a TOML document (`smol-toml`'s `stringify`): plain values first,
/// then sub-tables and arrays of tables; `null` object members are skipped.
pub fn stringify(value: &Value) -> Result<String, TomlError> {
    let Value::Object(map) = value else {
        return stringify_error("stringify can only be called with an object");
    };
    let mut text = stringify_table(None, map, "", MAX_DEPTH)?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canon(value: &Value) -> String {
        match value {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => js_number_to_string(n.as_f64().unwrap_or(0.0)),
            Value::String(s) => json_string(s),
            Value::Array(items) => {
                format!(
                    "[{}]",
                    items.iter().map(canon).collect::<Vec<_>>().join(",")
                )
            }
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort_by_key(|k| k.encode_utf16().collect::<Vec<u16>>());
                let parts: Vec<String> = keys
                    .iter()
                    .map(|k| format!("{}:{}", json_string(k), canon(&map[*k])))
                    .collect();
                format!("{{{}}}", parts.join(","))
            }
        }
    }

    #[test]
    fn valid_documents_match_smol_toml() {
        // (document, canonical value) observed with smol-toml 1.6.1 (lanes/f10/toml_probe.mjs).
        let cases: &[(&str, &str)] = &[
            ("", "{}"),
            ("a = 1", "{\"a\":1}"),
            (
                "a = 1\nb = 2.5\nc = true\nd = \"s\"",
                "{\"a\":1,\"b\":2.5,\"c\":true,\"d\":\"s\"}",
            ),
            (
                "a = 0x1F\nb = 0o17\nc = 0b101\nd = 1_000\ne = +5\nf = -7",
                "{\"a\":31,\"b\":15,\"c\":5,\"d\":1000,\"e\":5,\"f\":-7}",
            ),
            (
                "a = 1e3\nb = 6.02e23\nc = -0.0\nd = inf\ne = -inf\nf = nan\ng = 5e-1\nh = 1_0.5",
                "{\"a\":1000,\"b\":6.02e+23,\"c\":0,\"d\":null,\"e\":null,\"f\":null,\"g\":0.5,\"h\":10.5}",
            ),
            (
                "s = 'lit\\eral'\nt = \"esc\\t\\n\\\"\\\\\\u00e9\\U0001F600\"",
                "{\"s\":\"lit\\\\eral\",\"t\":\"esc\\t\\n\\\"\\\\\u{e9}\u{1F600}\"}",
            ),
            (
                "m = \"\"\"\nfirst\nsecond \\\n   third\"\"\"\nl = '''\nraw\n  text'''",
                "{\"l\":\"raw\\n  text\",\"m\":\"first\\nsecond third\"}",
            ),
            (
                "[t]\na = 1\n[t.u]\nb = 2\n[v]\nc = 3",
                "{\"t\":{\"a\":1,\"u\":{\"b\":2}},\"v\":{\"c\":3}}",
            ),
            (
                "[[arr]]\nx = 1\n[[arr]]\nx = 2\n[arr.sub]\ny = 3",
                "{\"arr\":[{\"x\":1},{\"sub\":{\"y\":3},\"x\":2}]}",
            ),
            (
                "a.b.c = 1\na.b.d = 2\n[x]\ny.z = 3",
                "{\"a\":{\"b\":{\"c\":1,\"d\":2}},\"x\":{\"y\":{\"z\":3}}}",
            ),
            (
                "arr = [1, 2,\n 3, # c\n]\nmixed = [1, \"a\", [true]]\nempty = []",
                "{\"arr\":[1,2,3],\"empty\":[],\"mixed\":[1,\"a\",[true]]}",
            ),
            (
                "inl = { a = 1, b = { c = [1, 2] }, \"d e\" = 'x' }",
                "{\"inl\":{\"a\":1,\"b\":{\"c\":[1,2]},\"d e\":\"x\"}}",
            ),
            (
                "# comment\na = 1 # trailing\n\n\n[t] # header comment\nb = 2",
                "{\"a\":1,\"t\":{\"b\":2}}",
            ),
            (
                "\"quoted key\" = 1\n'lit key' = 2\n3 = 4\nsub.\"k.k\" = 5",
                "{\"3\":4,\"lit key\":2,\"quoted key\":1,\"sub\":{\"k.k\":5}}",
            ),
            ("a = 1\r\nb = 2\r\n", "{\"a\":1,\"b\":2}"),
            (
                "[a.b.c]\nx = 1\n[a]\ny = 2",
                "{\"a\":{\"b\":{\"c\":{\"x\":1}},\"y\":2}}",
            ),
            (
                "[mcp_servers.fs]\ncommand = \"npx\"\nargs = [\"-y\", \"server\"]\n[mcp_servers.fs.env]\nKEY = \"v\"",
                "{\"mcp_servers\":{\"fs\":{\"args\":[\"-y\",\"server\"],\"command\":\"npx\",\"env\":{\"KEY\":\"v\"}}}}",
            ),
            ("[ a . b ]\nc = 1", "{\"a\":{\"b\":{\"c\":1}}}"),
            ("a = \"\"\"\"quoted\"\"\"\"", "{\"a\":\"\\\"quoted\\\"\"}"),
            ("a = 9007199254740991", "{\"a\":9007199254740991}"),
            ("a = \"tab\tok\"", "{\"a\":\"tab\\tok\"}"),
            ("a = [ [1, 2], [\"x\"] ]", "{\"a\":[[1,2],[\"x\"]]}"),
            ("[[a]]\n[[a]]\nb = 1", "{\"a\":[{},{\"b\":1}]}"),
            ("a = { }", "{\"a\":{}}"),
            (
                "x = [\n  { n = 1 },\n  { n = 2 },\n]",
                "{\"x\":[{\"n\":1},{\"n\":2}]}",
            ),
            (
                "model = \"gpt\"\n\n[model_providers.p]\nname = \"P\"\nbase_url = \"http://x\"",
                "{\"model\":\"gpt\",\"model_providers\":{\"p\":{\"base_url\":\"http://x\",\"name\":\"P\"}}}",
            ),
            ("a = {x = 1,}", "{\"a\":{\"x\":1}}"),
            ("a = {x = 1\n}", "{\"a\":{\"x\":1}}"),
            ("a = {\n  x = 1,\n  y = 2,\n}", "{\"a\":{\"x\":1,\"y\":2}}"),
            ("a = \"\\e\\x41\"", "{\"a\":\"\\u001bA\"}"),
            ("a. b = 1", "{\"a\":{\"b\":1}}"),
            ("x = 1_000.5_5", "{\"x\":1000.55}"),
            ("x = 0xDEAD_beef", "{\"x\":3735928559}"),
            ("x = 1E3", "{\"x\":1000}"),
            ("x = +inf", "{\"x\":null}"),
            ("x = -nan", "{\"x\":null}"),
            ("x = 0e0", "{\"x\":0}"),
            ("x = 5e+2", "{\"x\":500}"),
            ("a = '''\nx'''", "{\"a\":\"x\"}"),
            ("a = \"\"\"\r\nx\"\"\"", "{\"a\":\"x\"}"),
            ("a = \"\"\"a\\\n\n   b\"\"\"", "{\"a\":\"ab\"}"),
            ("a = '\t'", "{\"a\":\"\\t\"}"),
            ("a = 0x1_F", "{\"a\":31}"),
            ("a = -0", "{\"a\":0}"),
            ("a = +0", "{\"a\":0}"),
            ("a=1\n\n\n", "{\"a\":1}"),
        ];
        for (doc, expected) in cases {
            let value = parse(doc).unwrap_or_else(|e| panic!("{doc:?} failed: {e}"));
            assert_eq!(&canon(&value), expected, "parse({doc:?})");
        }
    }

    #[test]
    fn dates_and_times_become_strings_in_the_package_format() {
        let cases: &[(&str, &str)] = &[
            ("t = 07:32", "07:32:00.000"),
            ("t = 07:32:00.5", "07:32:00.500"),
            ("d = 1979-05-27", "1979-05-27"),
            ("dt = 1979-05-27T07:32:00Z", "1979-05-27T07:32:00.000Z"),
            ("dt = 1979-05-27 07:32:00", "1979-05-27T07:32:00.000"),
            (
                "dt = 1979-05-27T07:32:00-08:00",
                "1979-05-27T07:32:00.000-08:00",
            ),
            ("dt = 1979-05-27T07:32:00.999999", "1979-05-27T07:32:00.999"),
        ];
        for (doc, expected) in cases {
            let value = parse(doc).unwrap_or_default();
            let (_, text) = value
                .as_object()
                .and_then(|m| m.iter().next())
                .expect("one key");
            assert_eq!(text.as_str(), Some(*expected), "{doc:?}");
        }
        assert!(parse("a = 2024-13-01").is_err());
        assert!(parse("a = 2023-02-29").is_err());
    }

    #[test]
    fn invalid_documents_are_rejected() {
        let bad: &[&str] = &[
            "a = ",
            "a = 1\na = 2",
            "[t]\n[t]",
            "a = 1 b = 2",
            "a = [1, 2",
            "a = \"unterminated",
            "a = 'x\nb = 1",
            "[a]\nb = 1\n[a.b]",
            "a.b = 1\n[a]",
            "a = { x = 1 }\na.y = 2",
            "a = [1]\n[[a]]",
            "= 1",
            "a = 01",
            "a = 1__0",
            "a = _1",
            "a = 1.",
            "a = .5",
            "a = 0x",
            "a = +0x1",
            "a = \"\\q\"",
            "a = '''x",
            "[a",
            "key",
            "a = tru",
            "a = \"\u{1}\"",
            "[a]\n[a.b]\n[a]",
            "a = 1\n[a]",
            "[a]\nb = 1\n[a]\nc = 2",
            "a = 9223372036854775807",
            "a = -9007199254740992",
            "a = 'x' 'y'",
            "a = \"\"\"x\"\"\"\"\"\"",
            "[a.b]\n[a]\n[a.b]",
            "a.b = 1\na = 2",
            "a = nan1",
            "a = 1e",
            "a = 0b2",
            "a = 0o8",
            "a = 1\nb = a",
            "[a]b = 1",
            "a = [1,,2]",
            "a = [,]",
            "[a.]",
            "[.a]",
            "a = \"\\u00zz\"",
            "a = 00",
            "a = 1e+",
            "a = 1_e5",
        ];
        for doc in bad {
            assert!(parse(doc).is_err(), "{doc:?} must not parse");
        }
    }

    #[test]
    fn errors_carry_position_and_code_block() {
        let error = parse("a = 1\nb = 2\nc = ").expect_err("missing value");
        assert_eq!((error.line, error.column), (3, 5));
        assert!(error.message.starts_with("Invalid TOML document: "));
        assert!(error.message.contains("3:  c = \n"));
        let error = parse("a = 1\na = 2").expect_err("duplicate key");
        assert_eq!(error.line, 2);
    }

    #[test]
    fn stringify_matches_smol_toml() {
        use serde_json::json;
        let cases: Vec<(Value, &str)> = vec![
            (
                json!({"a":1,"b":"s","c":true,"d":[1,2],"e":{"f":1,"g":{"h":2}},"arr":[{"x":1},{"x":2}],"k k":1,"empty":{},"emptyArr":[],"f":1.5,"neg":-3}),
                "a = 1\nb = \"s\"\nc = true\nd = [ 1, 2 ]\n\"k k\" = 1\nemptyArr = []\nf = 1.5\nneg = -3\n\n[e]\nf = 1\n\n[e.g]\nh = 2\n\n[[arr]]\nx = 1\n\n[[arr]]\nx = 2\n\n[empty]\n",
            ),
            (
                json!({"model":"x","mcp_servers":{"fs":{"command":"npx","args":["-y","s"],"env":{"K":"v"}}}}),
                "model = \"x\"\n\n[mcp_servers.fs]\ncommand = \"npx\"\nargs = [ \"-y\", \"s\" ]\n\n[mcp_servers.fs.env]\nK = \"v\"\n",
            ),
            (
                json!({"nested":{"arr":[{"a":1,"sub":{"b":2}}]}}),
                "[[nested.arr]]\na = 1\n\n[nested.arr.sub]\nb = 2\n",
            ),
            (
                json!({"s":"quote\" back\\ nl\n tab\t del\u{7f} ctrl\u{1} \u{e9}\u{1F600}"}),
                "s = \"quote\\\" back\\\\ nl\\n tab\\t del\\u007f ctrl\\u0001 \u{e9}\u{1F600}\"\n",
            ),
            (json!({"a":null,"b":1}), "b = 1\n"),
            (
                json!({"top":1,"t":{"inner":[1,[2,3],"x"]},"u":{}}),
                "top = 1\n\n[t]\ninner = [ 1, [ 2, 3 ], \"x\" ]\n\n[u]\n",
            ),
            (json!({"a.b":{"c d":1}}), "[\"a.b\"]\n\"c d\" = 1\n"),
        ];
        for (value, expected) in &cases {
            assert_eq!(&stringify(value).unwrap_or_default(), expected, "{value}");
        }
        assert!(stringify(&json!([1])).is_err());
        assert!(stringify(&json!({"a": [1, null]})).is_err());
    }

    /// An integer of 64 bits keeps its digits, also where no float holds it; every other number is
    /// written as JavaScript writes it.
    #[test]
    fn stringify_writes_an_integer_with_its_own_digits() {
        use serde_json::json;
        let cases = [
            (json!(9_007_199_254_740_993_i64), "9007199254740993"),
            (json!(-9_007_199_254_740_993_i64), "-9007199254740993"),
            (json!(i64::MAX), "9223372036854775807"),
            (json!(42), "42"),
            (json!(1.5), "1.5"),
            (json!(3.0), "3"),
            (json!(1e17), "100000000000000000"),
            (json!(1e21), "1e+21"),
        ];
        let wrong: Vec<&str> = cases
            .iter()
            .filter(|(number, digits)| {
                stringify(&json!({ "a": number, "b": [number] })).unwrap_or_default()
                    != format!("a = {digits}\nb = [ {digits} ]\n")
            })
            .map(|(_, digits)| *digits)
            .collect();
        assert_eq!(wrong, Vec::<&str>::new());
    }

    #[test]
    fn stringify_then_parse_round_trips() {
        let doc = "model = \"gpt\"\n\n[model_providers.p]\nname = \"P\"\nbase_url = \"http://x\"\n\n[[servers]]\nid = 1\n\n[[servers]]\nid = 2\ntags = [ \"a\", \"b\" ]\n";
        let value = parse(doc).unwrap_or_default();
        assert_eq!(
            parse(&stringify(&value).unwrap_or_default()).unwrap_or_default(),
            value
        );
    }
}
