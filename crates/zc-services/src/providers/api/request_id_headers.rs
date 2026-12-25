//! Port of `packages/services/src/providers/api/requestIdHeaders.ts` (36 lines).
//!
//! Gives the headers of an API call a request id when they have none.
//!
//! [`HeadersInit`] has no Debug, because headers can hold a credential.
//!
//! Differences:
//! - The original's input is a `Headers`, a list of pairs or an object. An object is the list of its
//!   entries here. A [`Headers`] of this program checks nothing when it is filled, so
//!   [`with_request_id_header`] checks that form as it checks pairs.
//! - RECORDED DEVIATION: the engine's error for a refused value quotes the value (rows with
//!   `holdsValue`). The error here names the header and never its value.
//!
//! Proven by the 205 rows of lanes/t26/request_id_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured).

use serde_json::{Map, Value};
use zc_json::stringify::js_ordered;
use zc_net::headers::{Headers, is_valid_name};
use zc_shared::errors::SharedError;
use zc_shared::uuid::create_uuid;

/// The name of the header that holds the request id.
pub const REQUEST_ID_HEADER_NAME: &str = "x-request-id";

/// The headers a caller hands in.
#[derive(Clone)]
pub enum HeadersInit {
    /// Headers that were built before.
    Headers(Headers),
    /// Pairs of a name and a value, or the entries of an object.
    Pairs(Vec<(String, String)>),
}

fn pairs_of(headers: &Headers) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

fn type_error(message: String) -> SharedError {
    SharedError::Error {
        name: "TypeError".to_string(),
        message,
    }
}

/// Refuses a text with a character above U+00FF, as the engine does before it looks at any header.
fn assert_byte_string(text: &str) -> Result<(), SharedError> {
    match text
        .encode_utf16()
        .enumerate()
        .find(|(_, unit)| *unit > 255)
    {
        Some((at, unit)) => Err(type_error(format!(
            "Cannot convert argument to a ByteString because the character at index {at} has a \
             value of {unit} which is greater than 255."
        ))),
        None => Ok(()),
    }
}

/// Refuses what the engine's `Headers` refuses, in its order: the characters of every pair first,
/// then the name and the value of each.
fn assert_pairs(pairs: &[(String, String)]) -> Result<(), SharedError> {
    for (name, value) in pairs {
        assert_byte_string(name)?;
        assert_byte_string(value)?;
    }
    for (name, value) in pairs {
        if !is_valid_name(name) {
            return Err(type_error(format!(
                "Headers.append: \"{name}\" is an invalid header name."
            )));
        }
        if trimmed(value).contains(['\0', '\n', '\r']) {
            return Err(type_error(format!(
                "Headers.append: the value of \"{name}\" is an invalid header value."
            )));
        }
    }
    Ok(())
}

fn trimmed(value: &str) -> &str {
    value.trim_matches(['\t', '\n', '\r', ' '])
}

/// The pairs as the engine's `Headers` shows them: names in lower case and sorted, values trimmed,
/// repeated names joined, but for `set-cookie`, whose values stay apart.
fn shown(pairs: &[(String, String)]) -> Vec<(String, String)> {
    let mut shown: Vec<(String, String)> = Vec::new();
    for (name, value) in pairs {
        let name = name.to_ascii_lowercase();
        let value = trimmed(value);
        let earlier = shown
            .iter_mut()
            .find(|(existing, _)| *existing == name && name != "set-cookie");
        match earlier {
            Some((_, joined)) => {
                joined.push_str(if name == "cookie" { "; " } else { ", " });
                joined.push_str(value);
            }
            None => shown.push((name, value.to_string())),
        }
    }
    shown.sort_by(|(left, _), (right, _)| left.cmp(right));
    shown
}

/// The headers with a request id: names in lower case and in their order, values without white space
/// around them, repeated names joined. A name or a value that no header can have is a `TypeError`.
pub fn with_request_id_header(headers: Option<HeadersInit>) -> Result<Headers, SharedError> {
    let mut pairs = match headers {
        None => Vec::new(),
        Some(HeadersInit::Headers(headers)) => pairs_of(&headers),
        Some(HeadersInit::Pairs(pairs)) => pairs,
    };
    assert_pairs(&pairs)?;
    if !pairs
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(REQUEST_ID_HEADER_NAME))
    {
        pairs.push((REQUEST_ID_HEADER_NAME.to_string(), create_uuid()));
    }
    Ok(Headers::from_pairs(shown(&pairs)))
}

/// The headers with a request id as a record, in the order in which JavaScript walks an object. Pairs
/// keep their names as given, and the later of two equal names wins; nothing is checked.
pub fn with_request_id_header_record(headers: Option<HeadersInit>) -> Vec<(String, String)> {
    let pairs = match headers {
        None => Vec::new(),
        Some(HeadersInit::Headers(headers)) => shown(&pairs_of(&headers)),
        Some(HeadersInit::Pairs(pairs)) => pairs,
    };
    // An object takes no text as its prototype: that assignment does nothing.
    let mut record: Map<String, Value> = pairs
        .into_iter()
        .filter(|(name, _)| name != "__proto__")
        .map(|(name, value)| (name, Value::String(value)))
        .collect();
    if !record
        .keys()
        .any(|name| name.eq_ignore_ascii_case(REQUEST_ID_HEADER_NAME))
    {
        record.insert(REQUEST_ID_HEADER_NAME.to_string(), create_uuid().into());
    }
    js_ordered(record)
        .into_iter()
        .filter_map(|(name, value)| match value {
            Value::String(value) => Some((name, value)),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/request_id_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn pairs(value: &Value) -> Vec<(String, String)> {
        serde_json::from_value(value.clone()).expect("pairs")
    }

    fn input(row: &Value) -> Option<HeadersInit> {
        let given = pairs(&row["given"]);
        match row["form"].as_str().expect("a form") {
            "none" => None,
            "headers" => Some(HeadersInit::Headers(Headers::from_pairs(given))),
            _ => Some(HeadersInit::Pairs(given)),
        }
    }

    /// A random id becomes the word that stands for its form in the rows.
    fn masked(pairs: Vec<(String, String)>) -> Vec<(String, String)> {
        let is_id = |value: &str| {
            value.len() == 36
                && value.char_indices().all(|(at, unit)| match at {
                    8 | 13 | 18 | 23 => unit == '-',
                    14 => unit == '4',
                    19 => matches!(unit, '8' | '9' | 'a' | 'b'),
                    _ => matches!(unit, '0'..='9' | 'a'..='f'),
                })
        };
        pairs
            .into_iter()
            .map(|(name, value)| {
                let value = if is_id(&value) { "UUID".into() } else { value };
                (name, value)
            })
            .collect()
    }

    // Headers are compared and never printed: a failure names the case.

    #[test]
    fn the_headers_are_those_of_the_original_for_every_row() {
        let rows = rows("headers");
        assert_eq!(rows.len(), 101);
        for row in rows {
            let case = format!("{} as {}", row["name"], row["form"]);
            match with_request_id_header(input(&row)) {
                Ok(headers) => {
                    let found: Vec<(String, String)> = headers
                        .iter()
                        .map(|(name, value)| (name.to_string(), value.to_string()))
                        .collect();
                    assert!(row["answer"]["throws"].is_null(), "{case} is refused");
                    assert!(masked(found) == pairs(&row["answer"]["pairs"]), "{case}");
                }
                Err(SharedError::Error { name, message }) => {
                    assert!(row["answer"]["throws"] == name.as_str(), "{case} throws");
                    if row["answer"]["holdsValue"] == true {
                        assert_eq!(
                            message,
                            "Headers.append: the value of \"a\" is an invalid header value.",
                            "{case}"
                        );
                    } else {
                        assert!(row["answer"]["message"] == message.as_str(), "{case} text");
                    }
                }
                Err(_) => panic!("{case}: another error"),
            }
        }
    }

    #[test]
    fn the_record_is_that_of_the_original_for_every_row() {
        let rows = rows("record");
        assert_eq!(rows.len(), 101);
        for row in rows {
            let case = format!("{} as {}", row["name"], row["form"]);
            let found = masked(with_request_id_header_record(input(&row)));
            assert!(found == pairs(&row["answer"]["pairs"]), "{case}");
        }
    }

    #[test]
    fn two_calls_give_two_ids() {
        assert_eq!(rows("constant")[0]["value"], REQUEST_ID_HEADER_NAME);
        assert_eq!(rows("ids")[0]["differ"], true);
        let id = || {
            let headers = with_request_id_header(None).expect("no name to refuse");
            headers.get(REQUEST_ID_HEADER_NAME).map(str::to_string)
        };
        let (first, second) = (id(), id());
        assert!(first.is_some() && second.is_some());
        assert_ne!(first, second);
    }
}
