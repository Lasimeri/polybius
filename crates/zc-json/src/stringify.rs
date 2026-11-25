//! `JSON.stringify` for `serde_json::Value`, byte for byte.
//!
//! No TypeScript file is ported here; this module replaces `JSON.stringify(value)` and
//! `JSON.stringify(value, null, indent)`. It differs from `serde_json::to_string` in what
//! JavaScript does and `serde_json` does not:
//!
//! - numbers print as `String(n)` would (`1e+21`, `0.1`, `-0` as `0`), after the integer is
//!   converted to a double: an `i64` above 2^53 prints rounded, as it would after a JavaScript
//!   `JSON.parse`;
//! - object keys that are canonical array indices (`"0"`, `"17"`, up to `"4294967294"`) come
//!   first in ascending numeric order, then the other keys in insertion order: the order in
//!   which a JavaScript object enumerates its properties;
//! - `JSON.stringify(v, null, n)` indents with `n` (at most 10) spaces or with the first ten
//!   UTF-16 units of a gap string, and prints `[]` and `{}` for empty containers;
//! - `/`, U+007F, U+2028 and U+2029 are not escaped; control characters print as `\u00xx` in
//!   lower case, with the short forms `\b \t \n \f \r`.
//!
//! A Rust `str` cannot contain a lone surrogate, so the well-formed `JSON.stringify` rule for
//! them (print `\udXXX`) has nothing to act on. Test vectors were observed with `bun`
//! (`lanes/f03/obs_json.mjs`).

use serde::Serialize;
use serde_json::{Map, Value};

use crate::number::to_js_string;
use crate::utf16;

/// `JSON.stringify(value)`.
pub fn to_string(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, "", 0);
    out
}

/// `JSON.stringify(value, null, indent)`: `indent` spaces per level, capped at 10; 0 prints the
/// compact form.
pub fn to_string_pretty(value: &Value, indent: usize) -> String {
    let gap = " ".repeat(indent.min(10));
    to_string_with_gap(value, &gap)
}

/// `JSON.stringify(value, null, gap)` with a string gap such as `"\t"`: only the first ten
/// UTF-16 units of the gap are used, and an empty gap prints the compact form.
pub fn to_string_with_gap(value: &Value, gap: &str) -> String {
    let gap = utf16::truncate(gap, 10);
    let mut out = String::new();
    write_value(&mut out, value, gap, 0);
    out
}

/// `JSON.stringify` of any serializable Rust value: converts it to a [`Value`] (key order
/// preserved) and prints that.
pub fn stringify<T: Serialize + ?Sized>(value: &T) -> Result<String, serde_json::Error> {
    Ok(to_string(&serde_json::to_value(value)?))
}

/// `JSON.stringify(s)` for a string: the quoted and escaped literal.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_quoted(&mut out, s);
    out
}

fn write_quoted(out: &mut String, s: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push('"');
    let mut plain_from = 0;
    for (index, byte) in s.bytes().enumerate() {
        let short = match byte {
            b'"' => Some("\\\""),
            b'\\' => Some("\\\\"),
            0x08 => Some("\\b"),
            0x09 => Some("\\t"),
            0x0a => Some("\\n"),
            0x0c => Some("\\f"),
            0x0d => Some("\\r"),
            _ => None,
        };
        if short.is_none() && byte >= 0x20 {
            continue;
        }
        out.push_str(&s[plain_from..index]);
        plain_from = index + 1;
        match short {
            Some(text) => out.push_str(text),
            None => {
                out.push_str("\\u00");
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    out.push_str(&s[plain_from..]);
    out.push('"');
}

/// The array index that `key` spells, when it is canonical: digits only, no leading zero,
/// below 2^32 - 1.
fn array_index(key: &str) -> Option<u32> {
    let bytes = key.as_bytes();
    if bytes.is_empty() || bytes.len() > 10 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if bytes.len() > 1 && bytes[0] == b'0' {
        return None;
    }
    let value: u64 = key.parse().ok()?;
    if value >= u64::from(u32::MAX) {
        None
    } else {
        u32::try_from(value).ok()
    }
}

/// The entries of an object in JavaScript enumeration order.
fn ordered_entries(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut indexed: Vec<(u32, &String, &Value)> = Vec::new();
    let mut named: Vec<(&String, &Value)> = Vec::with_capacity(map.len());
    for (key, value) in map {
        match array_index(key) {
            Some(index) => indexed.push((index, key, value)),
            None => named.push((key, value)),
        }
    }
    if indexed.is_empty() {
        return named;
    }
    indexed.sort_by_key(|(index, _, _)| *index);
    let mut out: Vec<(&String, &Value)> = indexed.into_iter().map(|(_, k, v)| (k, v)).collect();
    out.extend(named);
    out
}

fn write_newline(out: &mut String, gap: &str, depth: usize) {
    out.push('\n');
    for _ in 0..depth {
        out.push_str(gap);
    }
}

fn write_number(out: &mut String, number: &serde_json::Number) {
    match number.as_f64() {
        Some(f) if f.is_finite() => out.push_str(&to_js_string(f)),
        _ => out.push_str("null"),
    }
}

fn write_value(out: &mut String, value: &Value, gap: &str, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => write_number(out, number),
        Value::String(text) => write_quoted(out, text),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (position, item) in items.iter().enumerate() {
                if position > 0 {
                    out.push(',');
                }
                if !gap.is_empty() {
                    write_newline(out, gap, depth + 1);
                }
                write_value(out, item, gap, depth + 1);
            }
            if !gap.is_empty() {
                write_newline(out, gap, depth);
            }
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (position, (key, item)) in ordered_entries(map).into_iter().enumerate() {
                if position > 0 {
                    out.push(',');
                }
                if !gap.is_empty() {
                    write_newline(out, gap, depth + 1);
                }
                write_quoted(out, key);
                out.push(':');
                if !gap.is_empty() {
                    out.push(' ');
                }
                write_value(out, item, gap, depth + 1);
            }
            if !gap.is_empty() {
                write_newline(out, gap, depth);
            }
            out.push('}');
        }
    }
}

/// The entries of an object in JavaScript enumeration order (`Object.entries`, `for in`,
/// `JSON.stringify`): canonical array-index keys first in ascending numeric order, then every
/// other key in insertion order. serde_json's ordered map alone keeps insertion order only.
pub fn js_entries(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    ordered_entries(map)
}

/// `map` rebuilt in JavaScript enumeration order (see [`js_entries`]). Use it wherever the
/// TypeScript builds an object whose keys may look like array indices and the order is visible
/// afterwards.
pub fn js_ordered(map: Map<String, Value>) -> Map<String, Value> {
    if map.keys().all(|key| array_index(key).is_none()) {
        return map;
    }
    let mut indexed: Vec<(u32, String, Value)> = Vec::new();
    let mut named: Vec<(String, Value)> = Vec::new();
    for (key, value) in map {
        match array_index(&key) {
            Some(index) => indexed.push((index, key, value)),
            None => named.push((key, value)),
        }
    }
    indexed.sort_by_key(|(index, _, _)| *index);
    let mut ordered = Map::new();
    for (_, key, value) in indexed {
        ordered.insert(key, value);
    }
    for (key, value) in named {
        ordered.insert(key, value);
    }
    ordered
}

/// `JSON.stringify` of a one-unit string, including a lone surrogate, which a Rust `String`
/// cannot hold: JavaScript prints it as a lower-case `\udXXX` escape.
pub fn quote_unit(unit: u16) -> String {
    match char::from_u32(u32::from(unit)) {
        Some(c) => quote(c.encode_utf8(&mut [0u8; 4])),
        None => format!("\"\\u{unit:04x}\""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(text: &str) -> Value {
        serde_json::from_str(text).unwrap_or(Value::Null)
    }

    #[test]
    fn matches_observed_json_stringify() {
        // (JSON text parsed by JSON.parse, JSON.stringify(v), JSON.stringify(v, null, 2))
        let vectors: &[(&str, &str, &str)] = &[
            ("null", "null", "null"),
            ("true", "true", "true"),
            ("false", "false", "false"),
            ("0", "0", "0"),
            ("-0", "0", "0"),
            ("1", "1", "1"),
            ("-1", "-1", "-1"),
            ("1.5", "1.5", "1.5"),
            ("1e21", "1e+21", "1e+21"),
            ("1e-7", "1e-7", "1e-7"),
            ("1E5", "100000", "100000"),
            ("0.1", "0.1", "0.1"),
            (
                "123456789012345678",
                "123456789012345680",
                "123456789012345680",
            ),
            ("9007199254740993", "9007199254740992", "9007199254740992"),
            (
                "18446744073709551615",
                "18446744073709552000",
                "18446744073709552000",
            ),
            (
                "-9223372036854775808",
                "-9223372036854776000",
                "-9223372036854776000",
            ),
            ("1.0", "1", "1"),
            ("100.0", "100", "100"),
            ("2.50", "2.5", "2.5"),
            ("5e-324", "5e-324", "5e-324"),
            (
                "0.30000000000000004",
                "0.30000000000000004",
                "0.30000000000000004",
            ),
            ("1e20", "100000000000000000000", "100000000000000000000"),
            ("\"\"", "\"\"", "\"\""),
            ("\"a\"", "\"a\"", "\"a\""),
            (
                "\"he said \\\"hi\\\"\"",
                "\"he said \\\"hi\\\"\"",
                "\"he said \\\"hi\\\"\"",
            ),
            (
                "\"back\\\\slash\"",
                "\"back\\\\slash\"",
                "\"back\\\\slash\"",
            ),
            (
                "\"line\\nbreak\\ttab\\rcr\\bback\\fform\"",
                "\"line\\nbreak\\ttab\\rcr\\bback\\fform\"",
                "\"line\\nbreak\\ttab\\rcr\\bback\\fform\"",
            ),
            (
                "\"\\u0000\\u0001\\u001f\\u007f\"",
                "\"\\u0000\\u0001\\u001f\u{7f}\"",
                "\"\\u0000\\u0001\\u001f\u{7f}\"",
            ),
            (
                "\"\\u2028\\u2029\"",
                "\"\u{2028}\u{2029}\"",
                "\"\u{2028}\u{2029}\"",
            ),
            (
                "\"\\u00e9\\u4e2d\\ud83d\\ude00\"",
                "\"\u{e9}\u{4e2d}\u{1f600}\"",
                "\"\u{e9}\u{4e2d}\u{1f600}\"",
            ),
            ("\"</script>\"", "\"</script>\"", "\"</script>\""),
            ("\"\\/\"", "\"/\"", "\"/\""),
            ("\"\\u0027&<>\"", "\"'&<>\"", "\"'&<>\""),
            ("\"\\ufffd\"", "\"\u{fffd}\"", "\"\u{fffd}\""),
            ("\"\\ufeff\"", "\"\u{feff}\"", "\"\u{feff}\""),
            ("[]", "[]", "[]"),
            ("{}", "{}", "{}"),
            ("[1,2,3]", "[1,2,3]", "[\n  1,\n  2,\n  3\n]"),
            ("[[],{}]", "[[],{}]", "[\n  [],\n  {}\n]"),
            ("{\"a\":1}", "{\"a\":1}", "{\n  \"a\": 1\n}"),
            (
                "{\"b\":1,\"a\":2}",
                "{\"b\":1,\"a\":2}",
                "{\n  \"b\": 1,\n  \"a\": 2\n}",
            ),
            (
                "{\"b\":1,\"2\":2,\"a\":3,\"1\":4}",
                "{\"1\":4,\"2\":2,\"b\":1,\"a\":3}",
                "{\n  \"1\": 4,\n  \"2\": 2,\n  \"b\": 1,\n  \"a\": 3\n}",
            ),
            (
                "{\"10\":1,\"9\":2,\"a\":3,\"01\":4,\"-1\":5,\"4294967294\":6,\"4294967295\":7}",
                "{\"9\":2,\"10\":1,\"4294967294\":6,\"a\":3,\"01\":4,\"-1\":5,\"4294967295\":7}",
                "{\n  \"9\": 2,\n  \"10\": 1,\n  \"4294967294\": 6,\n  \"a\": 3,\n  \"01\": 4,\n  \"-1\": 5,\n  \"4294967295\": 7\n}",
            ),
            (
                "{\"1\":1,\"0\":0}",
                "{\"0\":0,\"1\":1}",
                "{\n  \"0\": 0,\n  \"1\": 1\n}",
            ),
            ("{\"\":0}", "{\"\":0}", "{\n  \"\": 0\n}"),
            (
                "{\"a\":{\"b\":{\"c\":[1,{\"d\":null}]}}}",
                "{\"a\":{\"b\":{\"c\":[1,{\"d\":null}]}}}",
                "{\n  \"a\": {\n    \"b\": {\n      \"c\": [\n        1,\n        {\n          \"d\": null\n        }\n      ]\n    }\n  }\n}",
            ),
            (
                "{\"k\\u00e9y\":\"v\",\"\\ud83d\\ude00\":1}",
                "{\"k\u{e9}y\":\"v\",\"\u{1f600}\":1}",
                "{\n  \"k\u{e9}y\": \"v\",\n  \"\u{1f600}\": 1\n}",
            ),
            (
                "{\"a\\nb\":1,\"c\\\"d\":2}",
                "{\"a\\nb\":1,\"c\\\"d\":2}",
                "{\n  \"a\\nb\": 1,\n  \"c\\\"d\": 2\n}",
            ),
            (
                "[null,true,false,0,\"\",[],{}]",
                "[null,true,false,0,\"\",[],{}]",
                "[\n  null,\n  true,\n  false,\n  0,\n  \"\",\n  [],\n  {}\n]",
            ),
            (
                "{\"a\":[],\"b\":{},\"c\":[{}],\"d\":[[]]}",
                "{\"a\":[],\"b\":{},\"c\":[{}],\"d\":[[]]}",
                "{\n  \"a\": [],\n  \"b\": {},\n  \"c\": [\n    {}\n  ],\n  \"d\": [\n    []\n  ]\n}",
            ),
            (
                "{\"x\":[1,[2,[3,[4]]]]}",
                "{\"x\":[1,[2,[3,[4]]]]}",
                "{\n  \"x\": [\n    1,\n    [\n      2,\n      [\n        3,\n        [\n          4\n        ]\n      ]\n    ]\n  ]\n}",
            ),
            (
                "{\"__proto__\":1}",
                "{\"__proto__\":1}",
                "{\n  \"__proto__\": 1\n}",
            ),
            ("{\"a\":1,\"a\":2}", "{\"a\":2}", "{\n  \"a\": 2\n}"),
            (
                "[1.0,2.50,-0,1e0]",
                "[1,2.5,0,1]",
                "[\n  1,\n  2.5,\n  0,\n  1\n]",
            ),
            (
                "{\"n\":-0,\"m\":0.0}",
                "{\"n\":0,\"m\":0}",
                "{\n  \"n\": 0,\n  \"m\": 0\n}",
            ),
            (
                "[1e21,1e-7,123456789.123456789,0.000001,1e300,-1e-300]",
                "[1e+21,1e-7,123456789.12345679,0.000001,1e+300,-1e-300]",
                "[\n  1e+21,\n  1e-7,\n  123456789.12345679,\n  0.000001,\n  1e+300,\n  -1e-300\n]",
            ),
        ];
        for (input, compact, pretty) in vectors {
            let value = parse(input);
            assert_eq!(&to_string(&value), compact, "compact of {input}");
            assert_eq!(&to_string_pretty(&value, 2), pretty, "pretty of {input}");
            assert_eq!(&to_string_pretty(&value, 0), compact, "indent 0 of {input}");
        }
    }

    #[test]
    fn indent_widths_match_observed_json_stringify() {
        let value = parse("{\"a\":{\"b\":{\"c\":[1,{\"d\":null}]}}}");
        assert_eq!(
            to_string_pretty(&value, 1),
            "{\n \"a\": {\n  \"b\": {\n   \"c\": [\n    1,\n    {\n     \"d\": null\n    }\n   ]\n  }\n }\n}"
        );
        assert_eq!(
            to_string_pretty(&value, 4),
            "{\n    \"a\": {\n        \"b\": {\n            \"c\": [\n                1,\n                {\n                    \"d\": null\n                }\n            ]\n        }\n    }\n}"
        );
        let ten = to_string_pretty(&value, 10);
        assert_eq!(to_string_pretty(&value, 11), ten);
        assert_eq!(to_string_pretty(&value, 100), ten);
        assert!(ten.starts_with("{\n          \"a\": {\n                    \"b\": {\n"));
    }

    #[test]
    fn string_gaps_match_observed_json_stringify() {
        let value = parse("{\"a\":[1,{\"b\":2}],\"c\":{}}");
        let vectors: &[(&str, &str)] = &[
            (
                "\t",
                "{\n\t\"a\": [\n\t\t1,\n\t\t{\n\t\t\t\"b\": 2\n\t\t}\n\t],\n\t\"c\": {}\n}",
            ),
            (
                "--",
                "{\n--\"a\": [\n----1,\n----{\n------\"b\": 2\n----}\n--],\n--\"c\": {}\n}",
            ),
            (
                "abcdefghijklmnop",
                "{\nabcdefghij\"a\": [\nabcdefghijabcdefghij1,\nabcdefghijabcdefghij{\nabcdefghijabcdefghijabcdefghij\"b\": 2\nabcdefghijabcdefghij}\nabcdefghij],\nabcdefghij\"c\": {}\n}",
            ),
            ("", "{\"a\":[1,{\"b\":2}],\"c\":{}}"),
            (
                " ",
                "{\n \"a\": [\n  1,\n  {\n   \"b\": 2\n  }\n ],\n \"c\": {}\n}",
            ),
            (
                "ab\u{1f600}cdefgh",
                "{\nab\u{1f600}cdefgh\"a\": [\nab\u{1f600}cdefghab\u{1f600}cdefgh1,\nab\u{1f600}cdefghab\u{1f600}cdefgh{\nab\u{1f600}cdefghab\u{1f600}cdefghab\u{1f600}cdefgh\"b\": 2\nab\u{1f600}cdefghab\u{1f600}cdefgh}\nab\u{1f600}cdefgh],\nab\u{1f600}cdefgh\"c\": {}\n}",
            ),
            (
                "12345678901",
                "{\n1234567890\"a\": [\n123456789012345678901,\n12345678901234567890{\n123456789012345678901234567890\"b\": 2\n12345678901234567890}\n1234567890],\n1234567890\"c\": {}\n}",
            ),
        ];
        for (gap, expected) in vectors {
            assert_eq!(&to_string_with_gap(&value, gap), expected, "gap {gap:?}");
        }
        // Ten UTF-16 units of emoji are five whole emoji.
        let emoji = "\u{1f600}".repeat(6);
        let printed = to_string_with_gap(&value, &emoji);
        assert!(printed.starts_with("{\n\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}\"a\": ["));
    }

    #[test]
    fn quote_is_json_stringify_of_a_string() {
        assert_eq!(quote("plain"), "\"plain\"");
        assert_eq!(quote("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
        assert_eq!(quote("\u{1}\u{1f}"), "\"\\u0001\\u001f\"");
        assert_eq!(quote(""), "\"\"");
    }

    #[test]
    fn stringify_goes_through_serialize() {
        #[derive(Serialize)]
        struct Probe {
            zebra: u8,
            ratio: f64,
            tags: Vec<&'static str>,
        }
        let probe = Probe {
            zebra: 1,
            ratio: 1.0,
            tags: vec!["x"],
        };
        assert_eq!(
            stringify(&probe).unwrap_or_default(),
            "{\"zebra\":1,\"ratio\":1,\"tags\":[\"x\"]}"
        );
    }

    #[test]
    fn built_values_print_like_parsed_ones() {
        let built = json!({"b": 1, "2": 2, "a": [1.5, null, "x"], "1": {"k": false}});
        assert_eq!(
            to_string(&built),
            "{\"1\":{\"k\":false},\"2\":2,\"b\":1,\"a\":[1.5,null,\"x\"]}"
        );
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn js_order_puts_index_keys_first() {
        // Observed with bun: Object.keys({b: 1, "2": 2, "1": 3, "4294967295": 4, "01": 5}).
        let parsed: Value =
            serde_json::from_str(r#"{"b":1,"2":2,"1":3,"4294967295":4,"01":5}"#).unwrap();
        let Value::Object(map) = parsed else {
            panic!("fixture is an object")
        };
        let keys: Vec<&str> = js_entries(&map)
            .into_iter()
            .map(|(key, _)| key.as_str())
            .collect();
        assert_eq!(keys, ["1", "2", "b", "4294967295", "01"]);
        let ordered = js_ordered(map);
        assert_eq!(
            ordered.keys().map(String::as_str).collect::<Vec<_>>(),
            ["1", "2", "b", "4294967295", "01"]
        );
    }

    #[test]
    fn quote_unit_prints_lone_surrogates_like_javascript() {
        assert_eq!(quote_unit(0x61), "\"a\"");
        assert_eq!(quote_unit(0x22), "\"\\\"\"");
        assert_eq!(quote_unit(0xD83D), "\"\\ud83d\"");
    }
}
