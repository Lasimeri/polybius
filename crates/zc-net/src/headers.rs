//! `Headers`: a case-insensitive, order-preserving multimap of HTTP header fields.
//!
//! It replaces the WHATWG `Headers` class and Node's `IncomingHttpHeaders` as the ZCodium code
//! uses them. Names compare ASCII case-insensitively and keep the spelling of their first
//! insertion; entries keep insertion order (the order is visible on the wire). A name may occur
//! several times; [`Headers::get`] returns the first value, [`Headers::get_combined`] joins all
//! values with `", "` the way `Headers.get` does.
//!
//! Validation (token names, no control characters in values) is not done on insertion: the
//! request writer calls [`Headers::validate`], so a value built from untrusted text can never
//! reach the wire with a line break in it.
//!
//! The debug text holds no value: a value can be an authorization or a cookie.

use std::fmt;

use crate::error::NetError;

/// An ordered, case-insensitive multimap of header fields.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Headers {
    entries: Vec<(String, String)>,
}

/// The names in their order, and for each value its length in bytes, never the value.
impl fmt::Debug for Headers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Headers ")?;
        let mut map = f.debug_map();
        for (name, value) in &self.entries {
            map.entry(name, &format_args!("{} bytes", value.len()));
        }
        map.finish()
    }
}

impl Headers {
    /// An empty header list.
    pub fn new() -> Self {
        Headers {
            entries: Vec::new(),
        }
    }

    /// An empty header list with room for `capacity` fields.
    pub fn with_capacity(capacity: usize) -> Self {
        Headers {
            entries: Vec::with_capacity(capacity),
        }
    }

    /// Builds a list from `(name, value)` pairs, appending in order.
    pub fn from_pairs<I, K, V>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        let mut headers = Headers::new();
        for (name, value) in pairs {
            headers.append(name, value);
        }
        headers
    }

    /// Number of fields (a name that occurs twice counts twice).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when there is no field.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Adds a field after the existing ones (`Headers.append`).
    pub fn append(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.entries.push((name.into(), value.into()));
    }

    /// Replaces every field of that name by one: the first occurrence keeps its position and
    /// gets the new value, the others are removed; the field is appended when absent
    /// (`Headers.set`).
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        let value = value.into();
        let mut replaced = false;
        self.entries.retain_mut(|(existing, current)| {
            if !existing.eq_ignore_ascii_case(&name) {
                return true;
            }
            if replaced {
                return false;
            }
            replaced = true;
            *current = value.clone();
            true
        });
        if !replaced {
            self.entries.push((name, value));
        }
    }

    /// Adds the field only when no field of that name exists yet.
    pub fn set_if_absent(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        if !self.contains(&name) {
            self.entries.push((name, value.into()));
        }
    }

    /// The first value of the field, if any.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(existing, _)| existing.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Every value of the field, in order.
    pub fn get_all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.entries
            .iter()
            .filter(move |(existing, _)| existing.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// All values joined with `", "`, or `None` when the field is absent (`Headers.get`).
    pub fn get_combined(&self, name: &str) -> Option<String> {
        let mut joined: Option<String> = None;
        for value in self.get_all(name) {
            match joined.as_mut() {
                Some(text) => {
                    text.push_str(", ");
                    text.push_str(value);
                }
                None => joined = Some(value.to_string()),
            }
        }
        joined
    }

    /// True when a field of that name exists.
    pub fn contains(&self, name: &str) -> bool {
        self.entries
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
    }

    /// Removes every field of that name; returns how many were removed.
    pub fn remove(&mut self, name: &str) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|(existing, _)| !existing.eq_ignore_ascii_case(name));
        before - self.entries.len()
    }

    /// The fields as `(name, value)` in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// Appends every field of `other`.
    pub fn extend_from(&mut self, other: &Headers) {
        self.entries.extend(other.entries.iter().cloned());
    }

    /// The comma-separated tokens of every field of that name, lowercased and trimmed, empty
    /// tokens dropped (`Connection: keep-alive, Upgrade`, `Transfer-Encoding: gzip, chunked`).
    pub fn tokens(&self, name: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        for value in self.get_all(name) {
            for token in value.split(',') {
                let token = token.trim();
                if !token.is_empty() {
                    tokens.push(token.to_ascii_lowercase());
                }
            }
        }
        tokens
    }

    /// True when a comma-separated list field contains `token` (compared case-insensitively).
    pub fn has_token(&self, name: &str, token: &str) -> bool {
        self.tokens(name)
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(token))
    }

    /// The `Content-Length` value: `Ok(None)` when absent, an error when it is not a plain
    /// decimal number or when repeated fields disagree (RFC 9110 section 8.6; `5, 5` is
    /// accepted as a repeated identical value).
    pub fn content_length(&self) -> Result<Option<u64>, NetError> {
        let mut found: Option<u64> = None;
        for value in self.get_all("content-length") {
            for part in value.split(',') {
                let part = part.trim();
                if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(NetError::Protocol(format!(
                        "invalid Content-Length: {value:?}"
                    )));
                }
                let parsed: u64 = part.parse().map_err(|_| {
                    NetError::Protocol(format!("invalid Content-Length: {value:?}"))
                })?;
                match found {
                    Some(previous) if previous != parsed => {
                        return Err(NetError::Protocol(format!(
                            "conflicting Content-Length values: {previous} and {parsed}"
                        )));
                    }
                    _ => found = Some(parsed),
                }
            }
        }
        Ok(found)
    }

    /// The fields as lowercase names with the values of repeated names combined by `", "`,
    /// in order of first occurrence (the shape of the TypeScript `headersToRecord`).
    pub fn to_lowercase_record(&self) -> Vec<(String, String)> {
        let mut record: Vec<(String, String)> = Vec::new();
        for (name, value) in self.iter() {
            let lower = name.to_ascii_lowercase();
            match record.iter_mut().find(|(existing, _)| *existing == lower) {
                Some((_, joined)) => {
                    joined.push_str(", ");
                    joined.push_str(value);
                }
                None => record.push((lower, value.to_string())),
            }
        }
        record
    }

    /// Checks every field with [`is_valid_name`] and [`is_valid_value`].
    pub fn validate(&self) -> Result<(), NetError> {
        for (name, value) in self.iter() {
            if !is_valid_name(name) {
                return Err(NetError::Protocol(format!("invalid header name: {name:?}")));
            }
            if !is_valid_value(value) {
                return Err(NetError::Protocol(format!(
                    "invalid header value for {name}: control characters are not allowed"
                )));
            }
        }
        Ok(())
    }
}

impl<'a> IntoIterator for &'a Headers {
    type Item = (&'a str, &'a str);
    type IntoIter = Box<dyn Iterator<Item = (&'a str, &'a str)> + 'a>;

    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter())
    }
}

/// True for a non-empty RFC 9110 `token` (the grammar of a field name).
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(is_token_byte)
}

/// True when a field value has no NUL, CR, LF or other control character (horizontal tab is
/// allowed).
pub fn is_valid_value(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte == b'\t' || (byte >= 0x20 && byte != 0x7f))
}

/// True for the bytes allowed in an RFC 9110 `token`.
pub(crate) fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Headers {
        Headers::from_pairs([
            ("Content-Type", "application/json"),
            ("X-Multi", "a"),
            ("x-multi", "b"),
            ("Accept", "*/*"),
        ])
    }

    #[test]
    fn lookup_ignores_case_and_keeps_the_first_spelling() {
        let headers = sample();
        assert_eq!(headers.get("content-type"), Some("application/json"));
        assert_eq!(headers.get("CONTENT-TYPE"), Some("application/json"));
        assert_eq!(headers.get("missing"), None);
        assert!(headers.contains("ACCEPT"));
        let names: Vec<&str> = headers.iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Content-Type", "X-Multi", "x-multi", "Accept"]);
        assert_eq!(headers.len(), 4);
    }

    #[test]
    fn the_debug_text_names_the_fields_and_holds_no_value() {
        let headers = Headers::from_pairs([
            ("Authorization", "Bearer invented-token"),
            ("cookie", "sid=invented-session"),
            ("Accept", "*/*"),
        ]);
        let text = format!("{headers:?}");
        assert!(
            !text.contains("invented-token"),
            "the text holds the authorization"
        );
        assert!(
            !text.contains("invented-session"),
            "the text holds the cookie"
        );
        assert!(
            text == r#"Headers {"Authorization": 21 bytes, "cookie": 20 bytes, "Accept": 3 bytes}"#,
            "the text is not the names in their order with the lengths of the values"
        );
        assert_eq!(format!("{:?}", Headers::new()), "Headers {}");
    }

    #[test]
    fn multi_values_are_ordered_and_combinable() {
        let headers = sample();
        assert_eq!(headers.get_all("X-MULTI").collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(headers.get_combined("x-multi").as_deref(), Some("a, b"));
        assert_eq!(headers.get_combined("accept").as_deref(), Some("*/*"));
        assert_eq!(headers.get_combined("nope"), None);
    }

    #[test]
    fn set_replaces_in_place_and_drops_the_duplicates() {
        let mut headers = sample();
        headers.set("X-MULTI", "only");
        let fields: Vec<(&str, &str)> = headers.iter().collect();
        assert_eq!(
            fields,
            [
                ("Content-Type", "application/json"),
                ("X-Multi", "only"),
                ("Accept", "*/*")
            ]
        );
        headers.set("New", "1");
        assert_eq!(headers.iter().last(), Some(("New", "1")));
    }

    #[test]
    fn set_if_absent_and_remove() {
        let mut headers = sample();
        headers.set_if_absent("accept", "text/plain");
        headers.set_if_absent("User-Agent", "zc");
        assert_eq!(headers.get("accept"), Some("*/*"));
        assert_eq!(headers.get("user-agent"), Some("zc"));
        assert_eq!(headers.remove("X-multi"), 2);
        assert_eq!(headers.remove("X-multi"), 0);
        assert_eq!(headers.len(), 3);
    }

    #[test]
    fn token_lists_split_on_commas_across_fields() {
        let headers = Headers::from_pairs([
            ("Connection", "Keep-Alive, Upgrade"),
            ("connection", " close ,, "),
            ("Transfer-Encoding", "gzip, Chunked"),
        ]);
        assert_eq!(
            headers.tokens("connection"),
            ["keep-alive", "upgrade", "close"]
        );
        assert!(headers.has_token("CONNECTION", "Close"));
        assert!(headers.has_token("transfer-encoding", "chunked"));
        assert!(!headers.has_token("transfer-encoding", "identity"));
        assert!(headers.tokens("missing").is_empty());
    }

    #[test]
    fn content_length_rules() {
        let none = Headers::new();
        assert_eq!(none.content_length().unwrap(), None);
        assert_eq!(
            Headers::from_pairs([("Content-Length", "42")])
                .content_length()
                .unwrap(),
            Some(42)
        );
        let repeated = Headers::from_pairs([("Content-Length", "7, 7"), ("content-length", "7")]);
        assert_eq!(repeated.content_length().unwrap(), Some(7));
        for bad in [
            "-1",
            "+3",
            "1.5",
            "abc",
            "",
            "0x10",
            "99999999999999999999999",
        ] {
            let headers = Headers::from_pairs([("Content-Length", bad)]);
            assert!(
                headers.content_length().is_err(),
                "{bad:?} must be rejected"
            );
        }
        let conflicting = Headers::from_pairs([("Content-Length", "3"), ("Content-Length", "4")]);
        assert!(conflicting.content_length().is_err());
    }

    #[test]
    fn record_lowercases_and_combines() {
        let record = sample().to_lowercase_record();
        assert_eq!(
            record,
            [
                ("content-type".to_string(), "application/json".to_string()),
                ("x-multi".to_string(), "a, b".to_string()),
                ("accept".to_string(), "*/*".to_string()),
            ]
        );
    }

    #[test]
    fn validation_rejects_injection_and_bad_names() {
        assert!(sample().validate().is_ok());
        for bad_value in [
            "a\r\nInjected: 1",
            "a\nb",
            "a\rb",
            "nul\0",
            "bell\x07",
            "del\x7f",
        ] {
            let headers = Headers::from_pairs([("X-Test", bad_value)]);
            assert!(headers.validate().is_err(), "{bad_value:?}");
        }
        for bad_name in ["", "Bad Name", "Bad:Name", "Bad\nName", "caf\u{e9}", "a(b)"] {
            let headers = Headers::from_pairs([(bad_name, "v")]);
            assert!(headers.validate().is_err(), "{bad_name:?}");
        }
        assert!(Headers::from_pairs([("X-Tab", "a\tb")]).validate().is_ok());
        assert!(is_valid_name("X-Api-Key"));
        assert!(is_valid_name("anthropic-version"));
    }

    #[test]
    fn extend_and_into_iterator() {
        let mut first = Headers::from_pairs([("A", "1")]);
        first.extend_from(&Headers::from_pairs([("B", "2")]));
        let mut seen = Vec::new();
        for (name, value) in &first {
            seen.push(format!("{name}={value}"));
        }
        assert_eq!(seen, ["A=1", "B=2"]);
        assert!(!first.is_empty());
        assert!(Headers::with_capacity(4).is_empty());
    }
}
