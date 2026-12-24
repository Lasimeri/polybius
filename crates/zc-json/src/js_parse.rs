//! `JSON.parse` as the original's engine does it: the value, or the message of its `SyntaxError`.
//!
//! The engine is node's. The wording is the one RECORDED UNDER NODE v26.15.0
//! (`lanes/t23/engine_errors_probe.out` and `engine_errors_edges_probe.out`); node 24.14.0, which the
//! original's package names, is NOT MEASURED. A position and a column count UTF-16 units, as node
//! does; a line ends at LF, at CR LF and at a CR alone, not at U+2028 or U+2029.
//!
//! What node quotes of the source after `Unexpected token`, as the rows show it: the whole text up
//! to 20 units; of a longer text 10 units before the fault and 10 from it on. Three dots stand
//! behind the quote where something is cut off, and before it wherever the fault is at position
//! 10 or later.
//!
//! DIFFERENT HERE:
//! - THE DEPTH. A text nested deeper than 1,000 levels is refused: a value nested that deep cannot
//!   be dropped safely here. The text of that refusal, "Maximum call stack size exceeded.", is the
//!   port's own; node has none there. The four deep rows of the record: node parses 1,000, 1,001
//!   and 5,000 closed levels, and answers 200,000 open brackets with "Unexpected end of JSON
//!   input".
//! - Half a surrogate pair, in a value or in a quote that cuts a pair, reads U+FFFD: a Rust string
//!   cannot hold it.
//! - A number beyond the range of a double is the largest finite one (JavaScript: Infinity).

use serde_json::{Map, Value};

use crate::number::canonical;
use crate::stringify::js_ordered;

/// The nesting limit of [`js_json_parse`].
const MAX_JSON_DEPTH: usize = 1000;
/// How many units node quotes on each side of a fault in a long text.
const QUOTED_UNITS: usize = 10;
/// The texts that node names whole, without the unexpected token.
const NAMED_TEXTS: [&str; 4] = ["NaN", "Infinity", "undefined", "[object Object]"];

const NO_FIRST_NAME: &str = "Expected property name or '}' in JSON";
const NO_NEXT_NAME: &str = "Expected double-quoted property name in JSON";

struct Parser<'a> {
    text: &'a str,
    units: Vec<u16>,
    pos: usize,
}

/// An open container; an object holds the name whose value is being read.
enum Frame {
    Array(Vec<Value>),
    Object(Map<String, Value>, String),
}

impl Parser<'_> {
    /// The character at the position; half a pair reads U+FFFD.
    fn peek(&self) -> Option<char> {
        let unit = *self.units.get(self.pos)?;
        Some(char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    /// The next character that is no white space of JSON.
    fn significant(&mut self) -> Option<char> {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
        self.peek()
    }

    fn digit(&self) -> bool {
        self.peek().is_some_and(|c| c.is_ascii_digit())
    }

    fn digits(&mut self) {
        while self.digit() {
            self.pos += 1;
        }
    }

    /// `what`, with the position in the three forms node gives.
    fn at(&self, what: &str) -> String {
        let (mut line, mut line_start) = (1, 0);
        for (index, unit) in self.units[..self.pos].iter().enumerate() {
            let ends_line = match *unit {
                0x0A => true,
                0x0D => self.units.get(index + 1) != Some(&0x0A),
                _ => false,
            };
            if ends_line {
                line += 1;
                line_start = index + 1;
            }
        }
        let column = self.pos - line_start + 1;
        format!(
            "{what} at position {} (line {line} column {column})",
            self.pos
        )
    }

    /// The message for a character that may not stand here, or for the end of the text. A number or
    /// a string is named as such: it cuts a literal short (`tru1`), elsewhere it begins a value.
    fn unexpected(&self) -> String {
        let token = match self.peek() {
            None => return "Unexpected end of JSON input".to_owned(),
            Some('-' | '0'..='9') => return self.at("Unexpected number in JSON"),
            Some('"') => return self.at("Unexpected string in JSON"),
            Some(token) => token,
        };
        if NAMED_TEXTS.contains(&self.text) {
            return format!("\"{}\" is not valid JSON", self.text);
        }
        let length = self.units.len();
        let (mut start, mut end) = (0, length);
        let (mut before, mut after) = ("", "");
        if length > 2 * QUOTED_UNITS {
            // The dots stand in front from position 10 on, also where nothing is cut off there.
            if self.pos >= QUOTED_UNITS {
                start = self.pos - QUOTED_UNITS;
                before = "...";
            }
            if self.pos + QUOTED_UNITS < length {
                end = self.pos + QUOTED_UNITS;
                after = "...";
            }
        }
        let quoted = String::from_utf16_lossy(&self.units[start..end]);
        format!("Unexpected token '{token}', {before}\"{quoted}\"{after} is not valid JSON")
    }

    fn literal(&mut self, word: &str, value: Value) -> Result<Value, String> {
        for expected in word.chars() {
            if self.peek() != Some(expected) {
                return Err(self.unexpected());
            }
            self.pos += 1;
        }
        Ok(value)
    }

    /// The string whose opening quote is at the position.
    fn string(&mut self) -> Result<String, String> {
        self.pos += 1;
        let mut read: Vec<u16> = Vec::new();
        loop {
            let Some(&unit) = self.units.get(self.pos) else {
                return Err(self.at("Unterminated string in JSON"));
            };
            match unit {
                0x22 => {
                    self.pos += 1;
                    return Ok(String::from_utf16_lossy(&read));
                }
                0x5C => {
                    self.pos += 1;
                    read.push(self.escape()?);
                }
                0..0x20 => {
                    return Err(self.at("Bad control character in string literal in JSON"));
                }
                _ => {
                    read.push(unit);
                    self.pos += 1;
                }
            }
        }
    }

    /// The unit of the escape whose letter is at the position.
    fn escape(&mut self) -> Result<u16, String> {
        let Some(letter) = self.peek() else {
            return Err(self.unexpected());
        };
        let unit = match letter {
            '"' => 0x22,
            '\\' => 0x5C,
            '/' => 0x2F,
            'b' => 0x08,
            'f' => 0x0C,
            'n' => 0x0A,
            'r' => 0x0D,
            't' => 0x09,
            'u' => {
                self.pos += 1;
                return self.hex_unit();
            }
            // Node names a bad escape as one up to U+00FF, and as an unexpected token above.
            '\u{100}'.. => return Err(self.unexpected()),
            _ => return Err(self.at("Bad escaped character in JSON")),
        };
        self.pos += 1;
        Ok(unit)
    }

    /// The four hexadecimal digits at the position.
    fn hex_unit(&mut self) -> Result<u16, String> {
        let mut unit = 0;
        for _ in 0..4 {
            let digit = self.peek().and_then(|c| c.to_digit(16));
            let Some(digit) = digit.and_then(|digit| u16::try_from(digit).ok()) else {
                return Err(self.at("Bad Unicode escape in JSON"));
            };
            unit = (unit << 4) | digit;
            self.pos += 1;
        }
        Ok(unit)
    }

    /// The number whose sign or first digit is at the position. Integer-valued numbers in the safe
    /// range are integers (`-0` is `0`).
    fn number(&mut self) -> Result<Value, String> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.pos += 1;
            if !self.digit() {
                return Err(self.at("No number after minus sign in JSON"));
            }
        }
        if self.peek() == Some('0') {
            self.pos += 1;
            if self.digit() {
                return Err(self.at("Unexpected number in JSON"));
            }
        }
        self.digits();
        if self.peek() == Some('.') {
            self.pos += 1;
            if !self.digit() {
                return Err(self.at("Unterminated fractional number in JSON"));
            }
            self.digits();
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.pos += 1;
            }
            if !self.digit() {
                return Err(self.at("Exponent part is missing a number in JSON"));
            }
            self.digits();
        }
        let text = String::from_utf16_lossy(&self.units[start..self.pos]);
        let read = text.parse::<f64>().unwrap_or(f64::NAN);
        let finite = if read.is_infinite() {
            f64::MAX.copysign(read)
        } else {
            read
        };
        Ok(canonical(finite).map_or(Value::Null, Value::Number))
    }

    /// A property name with its colon; `missing` is the message where no string begins.
    fn name(&mut self, missing: &str) -> Result<String, String> {
        if self.significant() != Some('"') {
            return Err(self.at(missing));
        }
        let name = self.string()?;
        if self.significant() != Some(':') {
            return Err(self.at("Expected ':' after property name in JSON"));
        }
        self.pos += 1;
        Ok(name)
    }

    fn parse(&mut self) -> Result<Value, String> {
        let mut stack: Vec<Frame> = Vec::new();
        loop {
            let first = self.significant();
            if matches!(first, Some('[' | '{')) && stack.len() >= MAX_JSON_DEPTH {
                return Err("Maximum call stack size exceeded.".to_owned());
            }
            let mut value = match first {
                Some('[') => {
                    self.pos += 1;
                    if self.significant() != Some(']') {
                        stack.push(Frame::Array(Vec::new()));
                        continue;
                    }
                    self.pos += 1;
                    Value::Array(Vec::new())
                }
                Some('{') => {
                    self.pos += 1;
                    if self.significant() != Some('}') {
                        let name = self.name(NO_FIRST_NAME)?;
                        stack.push(Frame::Object(Map::new(), name));
                        continue;
                    }
                    self.pos += 1;
                    Value::Object(Map::new())
                }
                Some('"') => Value::String(self.string()?),
                Some('-' | '0'..='9') => self.number()?,
                Some('t') => self.literal("true", Value::Bool(true))?,
                Some('f') => self.literal("false", Value::Bool(false))?,
                Some('n') => self.literal("null", Value::Null)?,
                _ => return Err(self.unexpected()),
            };
            // The value is complete: hand it to the open containers, closing those that end here.
            loop {
                let next = self.significant();
                match stack.pop() {
                    None if next.is_none() => return Ok(value),
                    None => {
                        let what = "Unexpected non-whitespace character after JSON";
                        return Err(self.at(what));
                    }
                    Some(Frame::Array(mut items)) => {
                        items.push(value);
                        match next {
                            Some(',') => {
                                self.pos += 1;
                                stack.push(Frame::Array(items));
                                break;
                            }
                            Some(']') => value = Value::Array(items),
                            _ => {
                                let what = "Expected ',' or ']' after array element in JSON";
                                return Err(self.at(what));
                            }
                        }
                    }
                    Some(Frame::Object(mut map, name)) => {
                        map.insert(name, value);
                        match next {
                            Some(',') => {
                                self.pos += 1;
                                let name = self.name(NO_NEXT_NAME)?;
                                stack.push(Frame::Object(map, name));
                                break;
                            }
                            Some('}') => value = Value::Object(js_ordered(map)),
                            _ => {
                                let what = "Expected ',' or '}' after property value in JSON";
                                return Err(self.at(what));
                            }
                        }
                    }
                }
                self.pos += 1;
            }
        }
    }
}

/// `JSON.parse(text)`. The error is the `message` of the `SyntaxError` node throws, see the header.
pub fn js_json_parse(text: &str) -> Result<Value, String> {
    let units = text.encode_utf16().collect();
    let mut parser = Parser {
        text,
        units,
        pos: 0,
    };
    parser.parse()
}

#[cfg(test)]
mod tests {
    //! Expected values: `lanes/t23/engine_errors_probe.out`, recorded under node v26.15.0. The
    //! wording of node 24.14.0, which the original's package names, is not measured.

    use super::*;
    use crate::stringify::to_string;

    const RECORD: &str = include_str!("../../../lanes/t23/engine_errors_probe.out");
    const EDGES: &str = include_str!("../../../lanes/t23/engine_errors_edges_probe.out");

    /// The rows of one kind whose class, where they name one, is a JSON text.
    fn rows(kind: &str) -> Vec<Value> {
        rows_of(RECORD, kind)
    }

    fn rows_of(record: &str, kind: &str) -> Vec<Value> {
        record
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row of the record is JSON"))
            .filter(|row| row["kind"] == kind && (row["class"].is_null() || row["class"] == "json"))
            .collect()
    }

    /// A text of the record, given as a string or, where it cuts a pair in half, as UTF-16 units.
    /// A Rust string cannot hold half a pair: it reads U+FFFD there.
    fn text_of(row: &Value, name: &str) -> Option<String> {
        if let Some(text) = row[name].as_str() {
            return Some(text.to_owned());
        }
        let units = row[format!("{name}Units")].as_array()?;
        let units: Vec<u16> = units
            .iter()
            .map(|unit| unit.as_u64().and_then(|unit| u16::try_from(unit).ok()))
            .collect::<Option<_>>()
            .expect("the units of the record are UTF-16 units");
        Some(String::from_utf16_lossy(&units))
    }

    /// What node gives for the row, as the port can say it.
    fn expected(row: &Value) -> Result<String, String> {
        match text_of(row, "text") {
            Some(text) => Err(text),
            None => Ok(row["value"].as_str().expect("a value").to_owned()),
        }
    }

    /// Compares every row and prints at most 5 that differ.
    fn compare(rows: &[Value]) {
        let mut wrong = 0;
        for row in rows {
            let input = text_of(row, "input").expect("a row has an input");
            let want = match input.as_str() {
                // Two values a Rust value cannot hold: half a pair, a number beyond the range.
                "[\"\\ud800\"]" => Ok("[\"\u{fffd}\"]".to_owned()),
                "[1e400]" => Ok("[1.7976931348623157e+308]".to_owned()),
                _ => expected(row),
            };
            let got = js_json_parse(&input).map(|value| to_string(&value));
            if got != want {
                wrong += 1;
                if wrong <= 5 {
                    println!("input {input:?}\n  want {want:?}\n  got  {got:?}");
                }
            }
        }
        assert_eq!(wrong, 0, "of {} rows", rows.len());
    }

    #[test]
    fn every_row_of_the_table_is_nodes() {
        let rows = rows("table");
        assert_eq!(rows.len(), 266);
        compare(&rows);
    }

    #[test]
    fn the_inputs_of_the_older_records_and_of_the_port_give_nodes_texts() {
        let older = rows("record");
        assert_eq!(older.len(), 24);
        compare(&older);
        let port = rows("port");
        assert_eq!(port.len(), 24);
        compare(&port);
    }

    /// engine_errors_edges_probe.out: a literal cut by every kind of character.
    #[test]
    fn a_literal_cut_short_is_told_as_node_tells_it() {
        let rows = rows_of(EDGES, "cut");
        assert_eq!(rows.len(), 333);
        compare(&rows);
    }

    /// The same record: a backslash before a character of every range, a cut Unicode escape.
    #[test]
    fn a_bad_escape_is_told_as_node_tells_it() {
        let rows = rows_of(EDGES, "escape");
        assert_eq!(rows.len(), 132);
        compare(&rows);
    }

    /// The same record: a strange character at the place of every other rule, the ends of lines.
    #[test]
    fn strange_characters_and_line_ends_are_told_as_node_tells_them() {
        for (kind, count) in [("other", 200), ("line", 46)] {
            let rows = rows_of(EDGES, kind);
            assert_eq!(rows.len(), count, "{kind}");
            compare(&rows);
        }
    }

    #[test]
    fn a_text_nested_deeper_than_1000_levels_is_refused_where_node_parses_it() {
        let refused = "Maximum call stack size exceeded.";
        let deep = rows("deep");
        assert_eq!(deep.len(), 4);
        for row in deep {
            let depth = row["depth"].as_u64().expect("a depth");
            let depth = usize::try_from(depth).expect("a depth fits");
            let closing = if row["closed"] == true { depth } else { 0 };
            let input = format!("{}{}", "[".repeat(depth), "]".repeat(closing));
            // The error alone: a value nested this deep is not worth printing.
            let node = text_of(&row, "text");
            let got = js_json_parse(&input).err();
            if depth <= 1000 {
                assert_eq!(got, node, "depth {depth}");
            } else {
                assert_ne!(node.as_deref(), Some(refused), "depth {depth}");
                assert_eq!(got.as_deref(), Some(refused), "depth {depth}");
            }
        }
    }
}
