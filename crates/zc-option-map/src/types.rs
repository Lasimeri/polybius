//! Port of `packages/model-option-map/src/types.ts`: the JSON value types, the error types and
//! the program shapes of the restricted CEL language.
//!
//! Differences from the TypeScript:
//! - `JsonValue` and `JsonObject` are `serde_json::Value` and `serde_json::Map` (built with
//!   `preserve_order`); `JsonPrimitive` is a small enum because the parser keeps literals apart.
//! - `RestrictedCelValue` is an enum, so the TypeScript runtime check "input value must be a
//!   string or number" has no failing case for typed callers; it stays reachable through
//!   `evaluator::evaluate_restricted_cel_json`, which takes an untyped JSON value.
//! - A program is a struct holding its source and the closure that evaluates it (the TypeScript
//!   object literal with a `source` field and an `evaluate` function). Programs are immutable
//!   and shared as `Arc`.
//! - The error classes are structs; `OptionMapError` is the crate error enum that joins them for
//!   functions that can fail with either.
//! - A JavaScript object lists integer-like keys ("0", "1", ... below 2^32 - 1) first in
//!   ascending order, then the other keys in insertion order. Key order reaches request bodies,
//!   so `js_entries` and `js_ordered` reproduce that rule wherever the TypeScript builds or
//!   walks an object.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_rt::CancelReason;

/// Any JSON value (`JsonValue` in the TypeScript).
pub type JsonValue = Value;

/// A JSON object whose keys keep their insertion order (`JsonObject` in the TypeScript).
pub type JsonObject = Map<String, Value>;

/// A JSON value that is not an array or an object (`JsonPrimitive` in the TypeScript).
#[derive(Debug, Clone, PartialEq)]
pub enum JsonPrimitive {
    /// A string.
    String(String),
    /// A number (a JavaScript `number`, always finite and JSON-safe once parsed).
    Number(f64),
    /// A boolean.
    Bool(bool),
    /// `null`.
    Null,
}

/// The value bound to the option variable of an expression: a string or a number.
#[derive(Debug, Clone, PartialEq)]
pub enum RestrictedCelValue {
    /// A string value (a reasoning level such as `"high"`).
    String(String),
    /// A number value (a token limit such as `32000`).
    Number(f64),
}

impl From<&str> for RestrictedCelValue {
    fn from(value: &str) -> Self {
        RestrictedCelValue::String(value.to_owned())
    }
}

impl From<String> for RestrictedCelValue {
    fn from(value: String) -> Self {
        RestrictedCelValue::String(value)
    }
}

impl From<f64> for RestrictedCelValue {
    fn from(value: f64) -> Self {
        RestrictedCelValue::Number(value)
    }
}

impl From<i64> for RestrictedCelValue {
    fn from(value: i64) -> Self {
        RestrictedCelValue::Number(value as f64)
    }
}

impl From<u64> for RestrictedCelValue {
    fn from(value: u64) -> Self {
        RestrictedCelValue::Number(value as f64)
    }
}

/// The names an option variable can have in an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelOptionName {
    /// The reasoning level option (a string).
    #[serde(rename = "reasoningLevel")]
    ReasoningLevel,
    /// The maximum output tokens option (a number).
    #[serde(rename = "maxOutputTokens")]
    MaxOutputTokens,
}

impl ModelOptionName {
    /// The identifier the option has inside an expression (and in the TypeScript).
    pub fn as_str(self) -> &'static str {
        match self {
            ModelOptionName::ReasoningLevel => "reasoningLevel",
            ModelOptionName::MaxOutputTokens => "maxOutputTokens",
        }
    }
}

impl fmt::Display for ModelOptionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

type CelRun = dyn Fn(&RestrictedCelValue) -> Result<JsonValue, RestrictedCelError> + Send + Sync;
type MapRun = dyn Fn(&RestrictedCelValue) -> Result<JsonObject, RestrictedCelError> + Send + Sync;

/// A compiled restricted CEL expression (`RestrictedCelProgram`): its normalised source and the
/// function that evaluates it for one option value.
pub struct RestrictedCelProgram {
    /// The source text after trimming.
    pub source: String,
    run: Box<CelRun>,
}

impl RestrictedCelProgram {
    /// Builds a program from its source and its evaluation function.
    pub fn new(
        source: String,
        run: impl Fn(&RestrictedCelValue) -> Result<JsonValue, RestrictedCelError>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        RestrictedCelProgram {
            source,
            run: Box::new(run),
        }
    }

    /// Evaluates the program with `input` bound to the option variable.
    pub fn evaluate(&self, input: &RestrictedCelValue) -> Result<JsonValue, RestrictedCelError> {
        (self.run)(input)
    }
}

impl fmt::Debug for RestrictedCelProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestrictedCelProgram")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

/// A compiled model option map (`ModelOptionMapProgram`): a program whose result is always a
/// JSON object, the patch for one option.
pub struct ModelOptionMapProgram {
    /// The source text after trimming.
    pub source: String,
    run: Box<MapRun>,
}

impl ModelOptionMapProgram {
    /// Builds a map program from its source and its evaluation function.
    pub fn new(
        source: String,
        run: impl Fn(&RestrictedCelValue) -> Result<JsonObject, RestrictedCelError>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        ModelOptionMapProgram {
            source,
            run: Box::new(run),
        }
    }

    /// Evaluates the map with `input` bound to the option variable.
    pub fn evaluate(&self, input: &RestrictedCelValue) -> Result<JsonObject, RestrictedCelError> {
        (self.run)(input)
    }
}

impl fmt::Debug for ModelOptionMapProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelOptionMapProgram")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

/// A syntax or evaluation error of the restricted CEL language (`RestrictedCelError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictedCelError {
    /// The full message, `"<reason> at offset <n>"` (the `message` of the TypeScript error).
    pub message: String,
    /// The source offset in UTF-16 code units, as JavaScript counts string positions.
    pub offset: usize,
}

impl RestrictedCelError {
    /// The class name of the TypeScript error.
    pub const NAME: &'static str = "RestrictedCelError";

    /// An error for `message` at `offset`; the message gets the `at offset` suffix.
    pub fn new(message: impl AsRef<str>, offset: usize) -> Self {
        RestrictedCelError {
            message: format!("{} at offset {offset}", message.as_ref()),
            offset,
        }
    }
}

impl fmt::Display for RestrictedCelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RestrictedCelError {}

/// An error of the option map layer, such as conflicting write paths (`ModelOptionMapError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOptionMapError {
    /// The message, as in the TypeScript error.
    pub message: String,
}

impl ModelOptionMapError {
    /// The class name of the TypeScript error.
    pub const NAME: &'static str = "ModelOptionMapError";

    /// An error with `message`.
    pub fn new(message: impl Into<String>) -> Self {
        ModelOptionMapError {
            message: message.into(),
        }
    }
}

impl fmt::Display for ModelOptionMapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModelOptionMapError {}

/// The error enum of the crate: what a function that can fail with either error returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionMapError {
    /// A syntax or evaluation error of an expression.
    RestrictedCel(RestrictedCelError),
    /// An option map error.
    ModelOptionMap(ModelOptionMapError),
    /// The work was cancelled. Nothing in this crate blocks, so no function here returns it; it
    /// exists so that callers can convert every crate error into their own with one `From`.
    Cancelled(CancelReason),
}

impl fmt::Display for OptionMapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OptionMapError::RestrictedCel(error) => error.fmt(f),
            OptionMapError::ModelOptionMap(error) => error.fmt(f),
            OptionMapError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
        }
    }
}

impl std::error::Error for OptionMapError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            OptionMapError::RestrictedCel(error) => Some(error),
            OptionMapError::ModelOptionMap(error) => Some(error),
            OptionMapError::Cancelled(_) => None,
        }
    }
}

impl From<RestrictedCelError> for OptionMapError {
    fn from(error: RestrictedCelError) -> Self {
        OptionMapError::RestrictedCel(error)
    }
}

impl From<ModelOptionMapError> for OptionMapError {
    fn from(error: ModelOptionMapError) -> Self {
        OptionMapError::ModelOptionMap(error)
    }
}

/// The largest JavaScript array index, 2^32 - 2. Keys above it are ordinary string keys.
const MAX_ARRAY_INDEX: u64 = 4_294_967_294;

/// The numeric value of `key` when it is a canonical array index ("0", "7", "4294967294").
fn array_index(key: &str) -> Option<u64> {
    let bytes = key.as_bytes();
    if bytes.is_empty() || bytes.len() > 10 || (bytes.len() > 1 && bytes[0] == b'0') {
        return None;
    }
    if !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let value: u64 = key.parse().ok()?;
    (value <= MAX_ARRAY_INDEX).then_some(value)
}

/// The entries of `map` in the order `Object.entries` lists them for a JavaScript object:
/// integer-like keys ascending, then the other keys in insertion order.
pub(crate) fn js_entries(map: &JsonObject) -> Vec<(&String, &Value)> {
    let mut indexed: Vec<(u64, &String, &Value)> = Vec::new();
    let mut named: Vec<(&String, &Value)> = Vec::new();
    for (key, value) in map {
        match array_index(key) {
            Some(index) => indexed.push((index, key, value)),
            None => named.push((key, value)),
        }
    }
    indexed.sort_by_key(|entry| entry.0);
    indexed
        .into_iter()
        .map(|(_, key, value)| (key, value))
        .chain(named)
        .collect()
}

/// `map` reordered the way a JavaScript object holding the same properties enumerates them.
pub(crate) fn js_ordered(map: JsonObject) -> JsonObject {
    if map.keys().all(|key| array_index(key).is_none()) {
        return map;
    }
    let mut indexed: Vec<(u64, String, Value)> = Vec::new();
    let mut named: Vec<(String, Value)> = Vec::new();
    for (key, value) in map {
        match array_index(&key) {
            Some(index) => indexed.push((index, key, value)),
            None => named.push((key, value)),
        }
    }
    indexed.sort_by_key(|entry| entry.0);
    let mut ordered = JsonObject::new();
    for (_, key, value) in indexed {
        ordered.insert(key, value);
    }
    for (key, value) in named {
        ordered.insert(key, value);
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn error_message_carries_the_offset_suffix() {
        let error = RestrictedCelError::new("unexpected token", 7);
        assert_eq!(error.message, "unexpected token at offset 7");
        assert_eq!(error.offset, 7);
        assert_eq!(error.to_string(), "unexpected token at offset 7");
        assert_eq!(RestrictedCelError::NAME, "RestrictedCelError");
        assert_eq!(ModelOptionMapError::NAME, "ModelOptionMapError");
        assert_eq!(ModelOptionMapError::new("boom").to_string(), "boom");
    }

    #[test]
    fn crate_error_wraps_both_errors_and_keeps_the_message() {
        let cel: OptionMapError = RestrictedCelError::new("bad", 3).into();
        let map: OptionMapError = ModelOptionMapError::new("conflict").into();
        assert_eq!(cel.to_string(), "bad at offset 3");
        assert_eq!(map.to_string(), "conflict");
        assert!(std::error::Error::source(&cel).is_some());
        let cancelled = OptionMapError::Cancelled(CancelReason::User);
        assert_eq!(cancelled.to_string(), "cancelled: cancelled by the user");
        assert!(std::error::Error::source(&cancelled).is_none());
    }

    #[test]
    fn option_names_match_the_typescript_identifiers() {
        assert_eq!(ModelOptionName::ReasoningLevel.as_str(), "reasoningLevel");
        assert_eq!(
            ModelOptionName::MaxOutputTokens.to_string(),
            "maxOutputTokens"
        );
        assert_eq!(
            serde_json::to_string(&ModelOptionName::MaxOutputTokens)
                .ok()
                .as_deref(),
            Some("\"maxOutputTokens\"")
        );
        let parsed: Result<ModelOptionName, _> = serde_json::from_str("\"reasoningLevel\"");
        assert_eq!(parsed.ok(), Some(ModelOptionName::ReasoningLevel));
    }

    #[test]
    fn values_convert_from_rust_scalars() {
        assert_eq!(
            RestrictedCelValue::from("a"),
            RestrictedCelValue::String("a".into())
        );
        assert_eq!(
            RestrictedCelValue::from(String::from("b")),
            RestrictedCelValue::String("b".into())
        );
        assert_eq!(
            RestrictedCelValue::from(1.5_f64),
            RestrictedCelValue::Number(1.5)
        );
        assert_eq!(
            RestrictedCelValue::from(-2_i64),
            RestrictedCelValue::Number(-2.0)
        );
        assert_eq!(
            RestrictedCelValue::from(32_000_u64),
            RestrictedCelValue::Number(32_000.0)
        );
    }

    #[test]
    fn programs_run_their_closure_and_debug_prints_the_source() {
        let program = RestrictedCelProgram::new("x".into(), |input| match input {
            RestrictedCelValue::String(text) => Ok(json!(text)),
            RestrictedCelValue::Number(number) => {
                Err(RestrictedCelError::new(format!("n{number}"), 1))
            }
        });
        assert_eq!(program.evaluate(&"a".into()), Ok(json!("a")));
        assert_eq!(
            program.evaluate(&2.0.into()).map_err(|e| e.message),
            Err("n2 at offset 1".to_string())
        );
        assert!(format!("{program:?}").contains("source: \"x\""));
        let map = ModelOptionMapProgram::new("{}".into(), |_| Ok(JsonObject::new()));
        assert_eq!(map.evaluate(&1.0.into()), Ok(JsonObject::new()));
        assert!(format!("{map:?}").contains("ModelOptionMapProgram"));
    }

    fn keys(map: &JsonObject) -> Vec<&str> {
        map.keys().map(String::as_str).collect()
    }

    #[test]
    fn js_order_puts_array_indices_first_and_ascending() {
        let Value::Object(map) = json!({"b": 1, "2": 2, "1": 3, "a": 4, "0": 5}) else {
            panic!("object literal");
        };
        assert_eq!(keys(&js_ordered(map.clone())), ["0", "1", "2", "b", "a"]);
        let entries: Vec<&str> = js_entries(&map)
            .into_iter()
            .map(|(key, _)| key.as_str())
            .collect();
        assert_eq!(entries, ["0", "1", "2", "b", "a"]);
    }

    #[test]
    fn js_order_treats_only_canonical_indices_below_2_pow_32_minus_1_as_indices() {
        let Value::Object(map) = json!({
            "10": 1, "9": 2, "x": 3, "01": 4, "-1": 5, "1.5": 6,
            "4294967295": 7, "4294967294": 8, "": 9, "+1": 10
        }) else {
            panic!("object literal");
        };
        assert_eq!(
            keys(&js_ordered(map)),
            [
                "9",
                "10",
                "4294967294",
                "x",
                "01",
                "-1",
                "1.5",
                "4294967295",
                "",
                "+1"
            ]
        );
    }

    #[test]
    fn js_order_leaves_a_map_without_indices_untouched() {
        let Value::Object(map) = json!({"z": 1, "a": 2}) else {
            panic!("object literal");
        };
        assert_eq!(keys(&js_ordered(map)), ["z", "a"]);
    }
}
