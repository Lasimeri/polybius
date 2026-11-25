//! Validation issues and errors: the port of zod 4.6.5's `$ZodIssue` family and `ZodError`.
//!
//! There is no TypeScript file behind this module; it mirrors `zod/v4/core/errors.js`, the
//! English locale `zod/v4/locales/en.js` and `util.finalizeIssue`. An [`Issue`] serialises (via
//! [`Issue::to_json`]) to the same JSON object zod prints, including its key order, and
//! [`SchemaError`] displays like `ZodError.message` (the issues as pretty JSON, indent 2).
//!
//! Deviation: zod keeps the rejected `input` on raw issues but drops it when an issue is
//! finalized; the Rust issue never carries it, the default message is computed when the issue is
//! created, from the input at hand.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

/// Sentinel for "after every extra key" in the key-order layout of an [`Issue`].
const END: u8 = u8::MAX;

/// One step of an issue path: an object key or an array index (zod: `PropertyKey`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PathSegment {
    /// An object or record key.
    Key(String),
    /// An array or tuple index.
    Index(usize),
}

impl fmt::Display for PathSegment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PathSegment::Key(key) => f.write_str(key),
            PathSegment::Index(index) => write!(f, "{index}"),
        }
    }
}

impl From<&str> for PathSegment {
    fn from(key: &str) -> Self {
        PathSegment::Key(key.to_string())
    }
}

impl From<String> for PathSegment {
    fn from(key: String) -> Self {
        PathSegment::Key(key)
    }
}

impl From<usize> for PathSegment {
    fn from(index: usize) -> Self {
        PathSegment::Index(index)
    }
}

/// The `code` of an issue, with zod's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IssueCode {
    /// `invalid_type`: the value has the wrong JavaScript type.
    InvalidType,
    /// `too_big`: a maximum (value, length or size) is exceeded.
    TooBig,
    /// `too_small`: a minimum is not reached.
    TooSmall,
    /// `invalid_format`: a string does not have the required format.
    InvalidFormat,
    /// `not_multiple_of`: a number is not a multiple of its divisor.
    NotMultipleOf,
    /// `unrecognized_keys`: a strict object or exhaustive record has extra keys.
    UnrecognizedKeys,
    /// `invalid_union`: no union option matched.
    InvalidUnion,
    /// `invalid_key`: a record key failed its key schema.
    InvalidKey,
    /// `invalid_element`: a map or set element failed.
    InvalidElement,
    /// `invalid_value`: a literal or enum value did not match.
    InvalidValue,
    /// `custom`: a refinement or user issue.
    Custom,
}

impl IssueCode {
    /// The zod name of the code.
    pub fn as_str(self) -> &'static str {
        match self {
            IssueCode::InvalidType => "invalid_type",
            IssueCode::TooBig => "too_big",
            IssueCode::TooSmall => "too_small",
            IssueCode::InvalidFormat => "invalid_format",
            IssueCode::NotMultipleOf => "not_multiple_of",
            IssueCode::UnrecognizedKeys => "unrecognized_keys",
            IssueCode::InvalidUnion => "invalid_union",
            IssueCode::InvalidKey => "invalid_key",
            IssueCode::InvalidElement => "invalid_element",
            IssueCode::InvalidValue => "invalid_value",
            IssueCode::Custom => "custom",
        }
    }

    /// Parses a zod code name.
    pub fn from_name(name: &str) -> Option<IssueCode> {
        Some(match name {
            "invalid_type" => IssueCode::InvalidType,
            "too_big" => IssueCode::TooBig,
            "too_small" => IssueCode::TooSmall,
            "invalid_format" => IssueCode::InvalidFormat,
            "not_multiple_of" => IssueCode::NotMultipleOf,
            "unrecognized_keys" => IssueCode::UnrecognizedKeys,
            "invalid_union" => IssueCode::InvalidUnion,
            "invalid_key" => IssueCode::InvalidKey,
            "invalid_element" => IssueCode::InvalidElement,
            "invalid_value" => IssueCode::InvalidValue,
            "custom" => IssueCode::Custom,
            _ => return None,
        })
    }
}

/// A finalized validation issue: `{ ...extra, code, path, message }` in zod's key order.
///
/// Build issues with [`Issue::new`] and the builder methods, never with a struct literal: the
/// private layout fields remember where `code`, `path` and `message` sit among the extra keys.
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    /// The zod issue code.
    pub code: IssueCode,
    /// Where in the input the issue was found (outermost segment first).
    pub path: Vec<PathSegment>,
    /// The human readable message (zod's default English text unless overridden).
    pub message: String,
    /// Every other key of the zod issue (`expected`, `minimum`, `origin`, `keys`, ...), in order.
    pub extra: Map<String, Value>,
    code_pos: u8,
    path_pos: u8,
    message_pos: u8,
}

impl Issue {
    /// An issue with the given code and message, no path and no extra keys.
    pub fn new(code: IssueCode, message: impl Into<String>) -> Issue {
        Issue {
            code,
            path: Vec::new(),
            message: message.into(),
            extra: Map::new(),
            code_pos: 0,
            path_pos: END,
            message_pos: END,
        }
    }

    /// A `custom` issue with the given message.
    pub fn custom(message: impl Into<String>) -> Issue {
        Issue::new(IssueCode::Custom, message)
    }

    /// Appends an extra key (kept in insertion order).
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Issue {
        self.extra.insert(key.to_string(), value.into());
        self
    }

    /// Sets the path.
    pub fn at(mut self, path: Vec<PathSegment>) -> Issue {
        self.path = path;
        self
    }

    /// Places `code` after the first `pos` extra keys when serialised (default: first).
    pub fn code_at(mut self, pos: usize) -> Issue {
        self.code_pos = clamp_pos(pos);
        self
    }

    /// Places `path` after the first `pos` keys when serialised (default: last).
    pub fn path_at(mut self, pos: usize) -> Issue {
        self.path_pos = clamp_pos(pos);
        self
    }

    /// Places `message` after the first `pos` keys when serialised (default: last).
    pub fn message_at(mut self, pos: usize) -> Issue {
        self.message_pos = clamp_pos(pos);
        self
    }

    /// Prepends a path segment (zod: `prefixIssues`).
    pub fn prefix(&mut self, segment: PathSegment) {
        self.path.insert(0, segment);
    }

    /// The path rendered like `issue.path.join(".")`, or `<root>` when empty.
    pub fn path_string(&self) -> String {
        if self.path.is_empty() {
            return "<root>".to_string();
        }
        let parts: Vec<String> = self
            .path
            .iter()
            .map(|segment| segment.to_string())
            .collect();
        parts.join(".")
    }

    /// The issue as the JSON object zod prints, keys in zod's order.
    pub fn to_json(&self) -> Value {
        let path = Value::Array(
            self.path
                .iter()
                .map(|segment| match segment {
                    PathSegment::Key(key) => Value::String(key.clone()),
                    PathSegment::Index(index) => Value::from(*index),
                })
                .collect(),
        );
        let mut fixed: Vec<(usize, u8, &str, Value)> = vec![
            (
                pos_key(self.code_pos),
                0,
                "code",
                Value::String(self.code.as_str().to_string()),
            ),
            (pos_key(self.path_pos), 1, "path", path),
            (
                pos_key(self.message_pos),
                2,
                "message",
                Value::String(self.message.clone()),
            ),
        ];
        fixed.sort_by_key(|entry| (entry.0, entry.1));
        let mut fixed = fixed.into_iter().peekable();
        let mut out = Map::new();
        let mut placed = 0usize;
        for (key, value) in &self.extra {
            while let Some((_, _, name, value)) = fixed.next_if(|entry| entry.0 <= placed) {
                out.insert(name.to_string(), value);
                placed += 1;
            }
            out.insert(key.clone(), value.clone());
            placed += 1;
        }
        for (_, _, name, value) in fixed {
            out.insert(name.to_string(), value);
        }
        Value::Object(out)
    }

    /// Reads an issue back from its JSON form (the nested `errors` of an `invalid_union` issue).
    pub fn from_json(value: &Value) -> Option<Issue> {
        let object = value.as_object()?;
        let code = IssueCode::from_name(object.get("code")?.as_str()?)?;
        let message = object.get("message")?.as_str()?.to_string();
        let mut issue = Issue::new(code, message);
        for (position, (key, entry)) in object.iter().enumerate() {
            match key.as_str() {
                "code" => issue.code_pos = clamp_pos(position),
                "message" => issue.message_pos = clamp_pos(position),
                "path" => {
                    issue.path_pos = clamp_pos(position);
                    for segment in entry.as_array()? {
                        issue.path.push(match segment {
                            Value::String(key) => PathSegment::Key(key.clone()),
                            other => PathSegment::Index(other.as_u64()? as usize),
                        });
                    }
                }
                _ => {
                    issue.extra.insert(key.clone(), entry.clone());
                }
            }
        }
        Some(issue)
    }

    /// For an `invalid_union` issue: the issues of every option, in option order.
    pub fn union_errors(&self) -> Vec<Vec<Issue>> {
        let Some(Value::Array(options)) = self.extra.get("errors") else {
            return Vec::new();
        };
        options
            .iter()
            .map(|option| {
                option
                    .as_array()
                    .map(|issues| issues.iter().filter_map(Issue::from_json).collect())
                    .unwrap_or_default()
            })
            .collect()
    }
}

fn clamp_pos(pos: usize) -> u8 {
    u8::try_from(pos)
        .map(|value| value.min(END - 1))
        .unwrap_or(END - 1)
}

fn pos_key(pos: u8) -> usize {
    if pos == END {
        usize::MAX
    } else {
        usize::from(pos)
    }
}

/// The error of a failed parse: all issues, like `ZodError`.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaError {
    /// Every issue found, in zod's order.
    pub issues: Vec<Issue>,
}

impl SchemaError {
    /// An error holding the given issues.
    pub fn new(issues: Vec<Issue>) -> SchemaError {
        SchemaError { issues }
    }

    /// A one-issue `custom` error.
    pub fn custom(message: impl Into<String>) -> SchemaError {
        SchemaError {
            issues: vec![Issue::custom(message)],
        }
    }

    /// The issues as a JSON array (zod: `JSON.stringify(error.issues)` before formatting).
    pub fn issues_json(&self) -> Value {
        Value::Array(self.issues.iter().map(Issue::to_json).collect())
    }

    /// `ZodError.message`: the issues as JSON with indent 2.
    pub fn message(&self) -> String {
        zc_json::stringify::to_string_pretty(&self.issues_json(), 2)
    }
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SchemaError {}

/// A JSON number for `value` the way JavaScript would print it: integral values as integers.
pub(crate) fn js_number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9.0e18 {
        Value::from(value as i64)
    } else {
        Number::from_f64(value)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    }
}

/// `String(number)` of JavaScript.
pub(crate) fn number_string(value: f64) -> String {
    zc_json::number::to_js_string(value)
}

/// The JavaScript number of a JSON value (all JSON numbers are doubles in JavaScript).
pub(crate) fn as_number(value: &Value) -> Option<f64> {
    value.as_number().and_then(Number::as_f64)
}

/// zod's `util.parsedType`: the type name used in "received ..." messages.
pub(crate) fn parsed_type(input: Option<&Value>) -> &'static str {
    match input {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

/// zod's `util.stringifyPrimitive`.
pub(crate) fn stringify_primitive(value: &Value) -> String {
    match value {
        Value::String(text) => format!("\"{text}\""),
        Value::Number(number) => number_string(number.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(flag) => flag.to_string(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

fn join_values(values: &[Value], separator: &str) -> String {
    let parts: Vec<String> = values.iter().map(stringify_primitive).collect();
    parts.join(separator)
}

fn sizing_unit(origin: &str) -> Option<&'static str> {
    match origin {
        "string" => Some("characters"),
        "file" => Some("bytes"),
        "array" | "set" => Some("items"),
        "map" => Some("entries"),
        _ => None,
    }
}

fn extra_str<'a>(extra: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    extra.get(key).and_then(Value::as_str)
}

fn extra_number(extra: &Map<String, Value>, key: &str) -> String {
    match extra.get(key) {
        Some(Value::Number(number)) => number_string(number.as_f64().unwrap_or(f64::NAN)),
        Some(other) => other.to_string(),
        None => "undefined".to_string(),
    }
}

fn format_name(format: &str) -> &str {
    match format {
        "regex" => "input",
        "email" => "email address",
        "url" => "URL",
        "emoji" => "emoji",
        "uuid" => "UUID",
        "uuidv4" => "UUIDv4",
        "uuidv6" => "UUIDv6",
        "nanoid" => "nanoid",
        "guid" => "GUID",
        "cuid" => "cuid",
        "cuid2" => "cuid2",
        "ulid" => "ULID",
        "xid" => "XID",
        "ksuid" => "KSUID",
        "datetime" => "ISO datetime",
        "date" => "ISO date",
        "time" => "ISO time",
        "duration" => "ISO duration",
        "ipv4" => "IPv4 address",
        "ipv6" => "IPv6 address",
        "mac" => "MAC address",
        "cidrv4" => "IPv4 range",
        "cidrv6" => "IPv6 range",
        "base64" => "base64-encoded string",
        "base64url" => "base64url-encoded string",
        "json_string" => "JSON string",
        "e164" => "E.164 number",
        "currency_code" => "currency code",
        "credit_card" => "credit card number",
        "iban" => "IBAN",
        "jwt" => "JWT",
        "template_literal" => "input",
        other => other,
    }
}

/// zod's default English message (`locales/en.js`) for an issue with the given code and extra
/// keys. `received` is the [`parsed_type`] of the rejected value, used for "received ...".
pub(crate) fn default_message(
    code: IssueCode,
    extra: &Map<String, Value>,
    received: &str,
) -> String {
    match code {
        IssueCode::InvalidType => {
            let expected = extra_str(extra, "expected").unwrap_or("unknown");
            let expected = if expected == "nan" { "NaN" } else { expected };
            let received = match extra_str(extra, "received") {
                Some("Invalid Date") => "Date",
                Some(text) => text,
                None => received,
            };
            format!("Invalid input: expected {expected}, received {received}")
        }
        IssueCode::InvalidValue => {
            let values = extra.get("values").and_then(Value::as_array);
            match values {
                Some(values) if values.len() == 1 => {
                    format!(
                        "Invalid input: expected {}",
                        stringify_primitive(&values[0])
                    )
                }
                Some(values) => {
                    format!(
                        "Invalid option: expected one of {}",
                        join_values(values, "|")
                    )
                }
                None => "Invalid input".to_string(),
            }
        }
        IssueCode::TooBig => size_message(extra, true),
        IssueCode::TooSmall => size_message(extra, false),
        IssueCode::InvalidFormat => {
            let format = extra_str(extra, "format").unwrap_or("unknown");
            match format {
                "starts_with" => format!(
                    "Invalid string: must start with \"{}\"",
                    extra_str(extra, "prefix").unwrap_or("")
                ),
                "ends_with" => format!(
                    "Invalid string: must end with \"{}\"",
                    extra_str(extra, "suffix").unwrap_or("")
                ),
                "includes" => format!(
                    "Invalid string: must include \"{}\"",
                    extra_str(extra, "includes").unwrap_or("")
                ),
                "regex" => format!(
                    "Invalid string: must match pattern {}",
                    extra_str(extra, "pattern").unwrap_or("")
                ),
                other => format!("Invalid {}", format_name(other)),
            }
        }
        IssueCode::NotMultipleOf => {
            format!(
                "Invalid number: must be a multiple of {}",
                extra_number(extra, "divisor")
            )
        }
        IssueCode::UnrecognizedKeys => {
            let keys: Vec<Value> = extra
                .get("keys")
                .and_then(Value::as_array)
                .map(|keys| keys.to_vec())
                .unwrap_or_default();
            let plural = if keys.len() > 1 { "s" } else { "" };
            format!("Unrecognized key{plural}: {}", join_values(&keys, ", "))
        }
        IssueCode::InvalidKey => {
            format!(
                "Invalid key in {}",
                extra_str(extra, "origin").unwrap_or("undefined")
            )
        }
        IssueCode::InvalidUnion => {
            if let Some(options) = extra.get("options").and_then(Value::as_array)
                && !options.is_empty()
            {
                let listed: Vec<String> = options
                    .iter()
                    .map(|option| {
                        let text = match option {
                            Value::String(text) => text.clone(),
                            other => stringify_primitive(other),
                        };
                        format!("'{text}'")
                    })
                    .collect();
                return format!(
                    "Invalid discriminator value. Expected {}",
                    listed.join(" | ")
                );
            }
            if extra.get("inclusive") == Some(&Value::Bool(false)) {
                return "Invalid input: more than one option matched".to_string();
            }
            "Invalid input".to_string()
        }
        IssueCode::InvalidElement => {
            format!(
                "Invalid value in {}",
                extra_str(extra, "origin").unwrap_or("undefined")
            )
        }
        IssueCode::Custom => "Invalid input".to_string(),
    }
}

fn size_message(extra: &Map<String, Value>, big: bool) -> String {
    let exact = extra.get("exact") == Some(&Value::Bool(true));
    let inclusive = extra.get("inclusive") == Some(&Value::Bool(true));
    let limit = extra_number(extra, if big { "maximum" } else { "minimum" });
    let origin = extra_str(extra, "origin");
    let adjective = if exact {
        "exactly "
    } else if inclusive {
        if big { "<=" } else { ">=" }
    } else if big {
        "<"
    } else {
        ">"
    };
    let (head, name) = if big {
        ("Too big", origin.unwrap_or("value"))
    } else {
        ("Too small", origin.unwrap_or("undefined"))
    };
    match origin.and_then(sizing_unit) {
        Some(unit) => format!("{head}: expected {name} to have {adjective}{limit} {unit}"),
        None => format!("{head}: expected {name} to be {adjective}{limit}"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn invalid_type(expected: &str, input: Option<&Value>) -> Issue {
        let mut extra = Map::new();
        extra.insert("expected".to_string(), json!(expected));
        let message = default_message(IssueCode::InvalidType, &extra, parsed_type(input));
        Issue::new(IssueCode::InvalidType, message)
            .with("expected", expected)
            .code_at(1)
    }

    #[test]
    fn invalid_type_json_matches_zod() {
        let issue = invalid_type("string", Some(&json!(1)));
        assert_eq!(
            issue.to_json().to_string(),
            r#"{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received number"}"#
        );
    }

    #[test]
    fn key_layout_is_preserved_in_every_position() {
        let issue = Issue::custom("m")
            .with("params", json!({"k": 1}))
            .code_at(0)
            .path_at(1);
        assert_eq!(
            issue.to_json().to_string(),
            r#"{"code":"custom","path":[],"params":{"k":1},"message":"m"}"#
        );
        let issue = Issue::custom("m1")
            .message_at(1)
            .path_at(2)
            .at(vec!["a".into()]);
        assert_eq!(
            issue.to_json().to_string(),
            r#"{"code":"custom","message":"m1","path":["a"]}"#
        );
        let issue = Issue::custom("str").message_at(0).code_at(1);
        assert_eq!(
            issue.to_json().to_string(),
            r#"{"message":"str","code":"custom","path":[]}"#
        );
    }

    #[test]
    fn default_messages_match_the_english_locale() {
        let mut extra = Map::new();
        extra.insert("origin".to_string(), json!("string"));
        extra.insert("minimum".to_string(), json!(1));
        extra.insert("inclusive".to_string(), json!(true));
        assert_eq!(
            default_message(IssueCode::TooSmall, &extra, ""),
            "Too small: expected string to have >=1 characters"
        );
        extra.insert("exact".to_string(), json!(true));
        assert_eq!(
            default_message(IssueCode::TooSmall, &extra, ""),
            "Too small: expected string to have exactly 1 characters"
        );
        let mut number = Map::new();
        number.insert("origin".to_string(), json!("number"));
        number.insert("maximum".to_string(), json!(0.5));
        number.insert("inclusive".to_string(), json!(true));
        assert_eq!(
            default_message(IssueCode::TooBig, &number, ""),
            "Too big: expected number to be <=0.5"
        );
        let mut keys = Map::new();
        keys.insert("keys".to_string(), json!(["c", "d"]));
        assert_eq!(
            default_message(IssueCode::UnrecognizedKeys, &keys, ""),
            "Unrecognized keys: \"c\", \"d\""
        );
        let mut values = Map::new();
        values.insert("values".to_string(), json!(["a", "b"]));
        assert_eq!(
            default_message(IssueCode::InvalidValue, &values, ""),
            "Invalid option: expected one of \"a\"|\"b\""
        );
        values.insert("values".to_string(), json!([1]));
        assert_eq!(
            default_message(IssueCode::InvalidValue, &values, ""),
            "Invalid input: expected 1"
        );
    }

    #[test]
    fn issues_round_trip_through_json() {
        let issue = invalid_type("number", Some(&json!("x"))).at(vec!["a".into(), 2usize.into()]);
        let back = Issue::from_json(&issue.to_json()).expect("an issue object parses back");
        assert_eq!(back.to_json(), issue.to_json());
        assert_eq!(back.path_string(), "a.2");
        assert_eq!(Issue::custom("m").path_string(), "<root>");
    }

    #[test]
    fn schema_error_displays_like_zod_error_message() {
        let error = SchemaError::new(vec![invalid_type("string", Some(&json!(1)))]);
        assert_eq!(
            error.to_string(),
            "[\n  {\n    \"expected\": \"string\",\n    \"code\": \"invalid_type\",\n    \"path\": [],\n    \"message\": \"Invalid input: expected string, received number\"\n  }\n]"
        );
    }
}
