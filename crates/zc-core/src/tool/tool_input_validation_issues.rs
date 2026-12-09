//! Port of `apps/zcode-cli/packages/core/src/tool/tool-input-validation-issues.ts` (270 lines):
//! the issue objects of a tool input validation failure, built in the key order the
//! provider-visible JSON fallback prints.
//!
//! Differences from the original:
//! - `ToolInputValidationPath` (`Array<string | number>`) is a vector of
//!   [`ToolInputValidationPathSegment`] (`Key` / `Index`); the numbers of a validation path are
//!   array indices.
//! - The union `ToolInputValidationIssue` is an untagged enum of the eight issue structs; each
//!   literal `code` is a one-variant enum (a closed set of one value, PORTING 9), so every
//!   struct serializes its keys in the interface order. `code()`, `path()` and `message()` read
//!   the members every issue shares.
//! - `minimum` / `maximum` are `f64` and serialize as JavaScript prints them (`2`, never `2.0`).
//! - `value: unknown` is `Option<&Value>` (`None` is `undefined`); a JSON value is never a
//!   bigint, `NaN`, an infinity or an object with a prototype other than `Object.prototype`, so
//!   those branches of `formatIssueValue`, `specialNumberReceived` and `formatReceivedType`
//!   keep their JSON cases only (`specialNumberReceived` keeps its checks; they never fire).
//! - The anonymous `options` objects are `CreateTooSmallIssueOptions` (also
//!   `CreateTooBigIssueOptions`) and `CreateInvalidFormatIssueOptions`; `ToolInputTooSmallIssue
//!   ["origin"]` is [`ToolInputTooSmallIssueOrigin`].
//! - [`js_string`] is JavaScript's `String(value)` for a JSON value (crate-visible: the JSON
//!   Schema validator prints schema types with it).
//!
//! Every expected value in the tests is pinned by `lanes/t8/step5_probe.ts`.

use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use zc_json::number::{canonical, to_js_string};

// The insertion order of these fields goes straight into the provider-visible JSON fallback;
// it must stay stable and must not become a generic error object that is only semantically
// equivalent.

/// One segment of a [`ToolInputValidationPath`] (`string | number`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolInputValidationPathSegment {
    /// An array index (`number`).
    Index(usize),
    /// An object key (`string`).
    Key(String),
}

/// `ToolInputValidationPath`.
pub type ToolInputValidationPath = Vec<ToolInputValidationPathSegment>;

/// `ToolInputValidationIssue`: the union of the eight issue shapes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolInputValidationIssue {
    /// `ToolInputCustomIssue`
    Custom(ToolInputCustomIssue),
    /// `ToolInputInvalidFormatIssue`
    InvalidFormat(ToolInputInvalidFormatIssue),
    /// `ToolInputInvalidTypeIssue`
    InvalidType(ToolInputInvalidTypeIssue),
    /// `ToolInputInvalidValueIssue`
    InvalidValue(ToolInputInvalidValueIssue),
    /// `ToolInputUnrecognizedKeysIssue`
    UnrecognizedKeys(ToolInputUnrecognizedKeysIssue),
    /// `ToolInputTooSmallIssue`
    TooSmall(ToolInputTooSmallIssue),
    /// `ToolInputTooBigIssue`
    TooBig(ToolInputTooBigIssue),
    /// `ToolInputInvalidUnionIssue`
    InvalidUnion(ToolInputInvalidUnionIssue),
}

/// A one-variant enum for a literal `code` (`code: "custom"` and the like).
macro_rules! issue_code {
    ($(#[$doc:meta])* $name:ident, $variant:ident, $text:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            #[doc = concat!("`\"", $text, "\"`")]
            #[serde(rename = $text)]
            $variant,
        }

        impl $name {
            /// The literal text.
            pub fn as_str(self) -> &'static str {
                $text
            }
        }
    };
}

issue_code!(
    /// `ToolInputCustomIssue["code"]`.
    ToolInputCustomIssueCode,
    Custom,
    "custom"
);
issue_code!(
    /// `ToolInputInvalidFormatIssue["code"]`.
    ToolInputInvalidFormatIssueCode,
    InvalidFormat,
    "invalid_format"
);
issue_code!(
    /// `ToolInputInvalidTypeIssue["code"]`.
    ToolInputInvalidTypeIssueCode,
    InvalidType,
    "invalid_type"
);
issue_code!(
    /// `ToolInputInvalidValueIssue["code"]`.
    ToolInputInvalidValueIssueCode,
    InvalidValue,
    "invalid_value"
);
issue_code!(
    /// `ToolInputUnrecognizedKeysIssue["code"]`.
    ToolInputUnrecognizedKeysIssueCode,
    UnrecognizedKeys,
    "unrecognized_keys"
);
issue_code!(
    /// `ToolInputTooSmallIssue["code"]`.
    ToolInputTooSmallIssueCode,
    TooSmall,
    "too_small"
);
issue_code!(
    /// `ToolInputTooBigIssue["code"]`.
    ToolInputTooBigIssueCode,
    TooBig,
    "too_big"
);
issue_code!(
    /// `ToolInputInvalidUnionIssue["code"]`.
    ToolInputInvalidUnionIssueCode,
    InvalidUnion,
    "invalid_union"
);
issue_code!(
    /// `ToolInputInvalidFormatIssue["origin"]` (`"string"`).
    ToolInputInvalidFormatIssueOrigin,
    String,
    "string"
);

/// `ToolInputCustomIssue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInputCustomIssue {
    /// `"custom"`
    pub code: ToolInputCustomIssueCode,
    /// `path`
    pub path: ToolInputValidationPath,
    /// `message`
    pub message: String,
}

/// `ToolInputInvalidFormatIssue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInputInvalidFormatIssue {
    /// `origin?: "string"`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ToolInputInvalidFormatIssueOrigin>,
    /// `"invalid_format"`
    pub code: ToolInputInvalidFormatIssueCode,
    /// `format`
    pub format: String,
    /// `pattern?`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// `path`
    pub path: ToolInputValidationPath,
    /// `message`
    pub message: String,
}

/// `ToolInputInvalidTypeIssue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInputInvalidTypeIssue {
    /// `expected`
    pub expected: String,
    /// `format?`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// `"invalid_type"`
    pub code: ToolInputInvalidTypeIssueCode,
    /// `received?`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub received: Option<String>,
    /// `path`
    pub path: ToolInputValidationPath,
    /// `message`
    pub message: String,
}

/// `ToolInputInvalidValueIssue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInputInvalidValueIssue {
    /// `"invalid_value"`
    pub code: ToolInputInvalidValueIssueCode,
    /// `values`
    pub values: Vec<Value>,
    /// `path`
    pub path: ToolInputValidationPath,
    /// `message`
    pub message: String,
}

/// `ToolInputUnrecognizedKeysIssue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInputUnrecognizedKeysIssue {
    /// `"unrecognized_keys"`
    pub code: ToolInputUnrecognizedKeysIssueCode,
    /// `keys`
    pub keys: Vec<String>,
    /// `path`
    pub path: ToolInputValidationPath,
    /// `message`
    pub message: String,
}

/// `ToolInputTooSmallIssue["origin"]` (also `ToolInputTooBigIssue["origin"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolInputTooSmallIssueOrigin {
    /// `"array"`
    #[serde(rename = "array")]
    Array,
    /// `"number"`
    #[serde(rename = "number")]
    Number,
    /// `"string"`
    #[serde(rename = "string")]
    String,
}

impl ToolInputTooSmallIssueOrigin {
    /// The literal text.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Array => "array",
            Self::Number => "number",
            Self::String => "string",
        }
    }
}

/// `ToolInputTooBigIssue["origin"]`.
pub type ToolInputTooBigIssueOrigin = ToolInputTooSmallIssueOrigin;

/// `ToolInputTooSmallIssue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInputTooSmallIssue {
    /// `origin`
    pub origin: ToolInputTooSmallIssueOrigin,
    /// `"too_small"`
    pub code: ToolInputTooSmallIssueCode,
    /// `minimum`
    #[serde(serialize_with = "serialize_js_number")]
    pub minimum: f64,
    /// `inclusive`
    pub inclusive: bool,
    /// `exact?: true`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact: Option<bool>,
    /// `path`
    pub path: ToolInputValidationPath,
    /// `message`
    pub message: String,
}

/// `ToolInputTooBigIssue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInputTooBigIssue {
    /// `origin`
    pub origin: ToolInputTooBigIssueOrigin,
    /// `"too_big"`
    pub code: ToolInputTooBigIssueCode,
    /// `maximum`
    #[serde(serialize_with = "serialize_js_number")]
    pub maximum: f64,
    /// `inclusive`
    pub inclusive: bool,
    /// `exact?: true`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact: Option<bool>,
    /// `path`
    pub path: ToolInputValidationPath,
    /// `message`
    pub message: String,
}

/// `ToolInputInvalidUnionIssue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInputInvalidUnionIssue {
    /// `"invalid_union"`
    pub code: ToolInputInvalidUnionIssueCode,
    /// `errors`
    pub errors: Vec<Vec<ToolInputValidationIssue>>,
    /// `path`
    pub path: ToolInputValidationPath,
    /// `message` (always `"Invalid input"`)
    pub message: String,
}

impl ToolInputValidationIssue {
    /// `issue.code`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Custom(issue) => issue.code.as_str(),
            Self::InvalidFormat(issue) => issue.code.as_str(),
            Self::InvalidType(issue) => issue.code.as_str(),
            Self::InvalidValue(issue) => issue.code.as_str(),
            Self::UnrecognizedKeys(issue) => issue.code.as_str(),
            Self::TooSmall(issue) => issue.code.as_str(),
            Self::TooBig(issue) => issue.code.as_str(),
            Self::InvalidUnion(issue) => issue.code.as_str(),
        }
    }

    /// `issue.path`.
    pub fn path(&self) -> &[ToolInputValidationPathSegment] {
        match self {
            Self::Custom(issue) => &issue.path,
            Self::InvalidFormat(issue) => &issue.path,
            Self::InvalidType(issue) => &issue.path,
            Self::InvalidValue(issue) => &issue.path,
            Self::UnrecognizedKeys(issue) => &issue.path,
            Self::TooSmall(issue) => &issue.path,
            Self::TooBig(issue) => &issue.path,
            Self::InvalidUnion(issue) => &issue.path,
        }
    }

    /// `issue.message`.
    pub fn message(&self) -> &str {
        match self {
            Self::Custom(issue) => &issue.message,
            Self::InvalidFormat(issue) => &issue.message,
            Self::InvalidType(issue) => &issue.message,
            Self::InvalidValue(issue) => &issue.message,
            Self::UnrecognizedKeys(issue) => &issue.message,
            Self::TooSmall(issue) => &issue.message,
            Self::TooBig(issue) => &issue.message,
            Self::InvalidUnion(issue) => &issue.message,
        }
    }
}

/// `From` each issue struct into the union (TypeScript widens implicitly).
macro_rules! issue_into_union {
    ($($issue:ident => $variant:ident),* $(,)?) => {
        $(
            impl From<$issue> for ToolInputValidationIssue {
                fn from(issue: $issue) -> Self {
                    Self::$variant(issue)
                }
            }
        )*
    };
}

issue_into_union!(
    ToolInputCustomIssue => Custom,
    ToolInputInvalidFormatIssue => InvalidFormat,
    ToolInputInvalidTypeIssue => InvalidType,
    ToolInputInvalidValueIssue => InvalidValue,
    ToolInputUnrecognizedKeysIssue => UnrecognizedKeys,
    ToolInputTooSmallIssue => TooSmall,
    ToolInputTooBigIssue => TooBig,
    ToolInputInvalidUnionIssue => InvalidUnion,
);

/// A bound printed the way `JSON.stringify` prints a JavaScript number (`NaN` and the
/// infinities print `null`).
fn serialize_js_number<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    match canonical(*value) {
        Some(number) => number.serialize(serializer),
        None => serializer.serialize_unit(),
    }
}

/// `createInvalidTypeIssue`.
pub fn create_invalid_type_issue(
    value: Option<&Value>,
    schema_type: &Value,
    path: &[ToolInputValidationPathSegment],
) -> ToolInputInvalidTypeIssue {
    let ExpectedType { expected, format } = expected_type(value, schema_type);
    let received = special_number_received(value);
    let message = format!(
        "Invalid input: expected {expected}, received {}",
        format_received_type(value)
    );

    if let Some(format) = format {
        return ToolInputInvalidTypeIssue {
            expected,
            format: Some(format.to_string()),
            code: ToolInputInvalidTypeIssueCode::InvalidType,
            received: None,
            path: path.to_vec(),
            message,
        };
    }
    if let Some(received) = received {
        return ToolInputInvalidTypeIssue {
            expected,
            format: None,
            code: ToolInputInvalidTypeIssueCode::InvalidType,
            received: Some(received.to_string()),
            path: path.to_vec(),
            message,
        };
    }
    ToolInputInvalidTypeIssue {
        expected,
        format: None,
        code: ToolInputInvalidTypeIssueCode::InvalidType,
        received: None,
        path: path.to_vec(),
        message,
    }
}

/// `createInvalidValueIssue`.
pub fn create_invalid_value_issue(
    values: &[Value],
    path: &[ToolInputValidationPathSegment],
) -> ToolInputInvalidValueIssue {
    ToolInputInvalidValueIssue {
        code: ToolInputInvalidValueIssueCode::InvalidValue,
        values: values.to_vec(),
        path: path.to_vec(),
        message: if values.len() == 1 {
            format!("Invalid input: expected {}", format_issue_value(&values[0]))
        } else {
            format!(
                "Invalid option: expected one of {}",
                format_issue_values(values, "|")
            )
        },
    }
}

/// `createUnrecognizedKeysIssue`.
pub fn create_unrecognized_keys_issue(
    keys: &[String],
    path: &[ToolInputValidationPathSegment],
) -> ToolInputUnrecognizedKeysIssue {
    let key_values: Vec<Value> = keys.iter().cloned().map(Value::String).collect();
    ToolInputUnrecognizedKeysIssue {
        code: ToolInputUnrecognizedKeysIssueCode::UnrecognizedKeys,
        keys: keys.to_vec(),
        path: path.to_vec(),
        message: format!(
            "Unrecognized key{}: {}",
            if keys.len() > 1 { "s" } else { "" },
            format_issue_values(&key_values, ", ")
        ),
    }
}

/// The `options` of [`create_too_small_issue`] (`{ exact?: boolean; inclusive?: boolean }`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CreateTooSmallIssueOptions {
    /// `exact?`
    pub exact: Option<bool>,
    /// `inclusive?` (default `true`)
    pub inclusive: Option<bool>,
}

/// The `options` of [`create_too_big_issue`].
pub type CreateTooBigIssueOptions = CreateTooSmallIssueOptions;

/// `createTooSmallIssue`.
pub fn create_too_small_issue(
    origin: ToolInputTooSmallIssueOrigin,
    minimum: f64,
    path: &[ToolInputValidationPathSegment],
    options: Option<CreateTooSmallIssueOptions>,
) -> ToolInputTooSmallIssue {
    let options = options.unwrap_or_default();
    let inclusive = options.inclusive.unwrap_or(true);
    ToolInputTooSmallIssue {
        origin,
        code: ToolInputTooSmallIssueCode::TooSmall,
        minimum,
        inclusive,
        exact: (options.exact == Some(true)).then_some(true),
        path: path.to_vec(),
        message: format_size_issue_message(SizeIssueCode::TooSmall, origin, minimum, inclusive),
    }
}

/// `createTooBigIssue`.
pub fn create_too_big_issue(
    origin: ToolInputTooBigIssueOrigin,
    maximum: f64,
    path: &[ToolInputValidationPathSegment],
    options: Option<CreateTooBigIssueOptions>,
) -> ToolInputTooBigIssue {
    let options = options.unwrap_or_default();
    let inclusive = options.inclusive.unwrap_or(true);
    ToolInputTooBigIssue {
        origin,
        code: ToolInputTooBigIssueCode::TooBig,
        maximum,
        inclusive,
        exact: (options.exact == Some(true)).then_some(true),
        path: path.to_vec(),
        message: format_size_issue_message(SizeIssueCode::TooBig, origin, maximum, inclusive),
    }
}

/// `createInvalidUnionIssue`.
pub fn create_invalid_union_issue(
    errors: Vec<Vec<ToolInputValidationIssue>>,
    path: &[ToolInputValidationPathSegment],
) -> ToolInputInvalidUnionIssue {
    ToolInputInvalidUnionIssue {
        code: ToolInputInvalidUnionIssueCode::InvalidUnion,
        errors,
        path: path.to_vec(),
        message: "Invalid input".to_string(),
    }
}

/// `createCustomIssue`.
pub fn create_custom_issue(
    message: &str,
    path: &[ToolInputValidationPathSegment],
) -> ToolInputCustomIssue {
    ToolInputCustomIssue {
        code: ToolInputCustomIssueCode::Custom,
        path: path.to_vec(),
        message: message.to_string(),
    }
}

/// The `options` of [`create_invalid_format_issue`] (`{ origin?: "string"; pattern?: string }`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateInvalidFormatIssueOptions {
    /// `origin?`
    pub origin: Option<ToolInputInvalidFormatIssueOrigin>,
    /// `pattern?`
    pub pattern: Option<String>,
}

/// `createInvalidFormatIssue`.
pub fn create_invalid_format_issue(
    format: &str,
    message: &str,
    path: &[ToolInputValidationPathSegment],
    options: Option<CreateInvalidFormatIssueOptions>,
) -> ToolInputInvalidFormatIssue {
    let options = options.unwrap_or_default();
    ToolInputInvalidFormatIssue {
        origin: options.origin,
        code: ToolInputInvalidFormatIssueCode::InvalidFormat,
        format: format.to_string(),
        pattern: options.pattern,
        path: path.to_vec(),
        message: message.to_string(),
    }
}

/// What `expectedType` returns: `{ expected: string; format?: string }`.
struct ExpectedType {
    expected: String,
    format: Option<&'static str>,
}

fn expected_type(value: Option<&Value>, schema_type: &Value) -> ExpectedType {
    if schema_type.as_str() == Some("integer") {
        if value.and_then(Value::as_f64).is_some_and(f64::is_finite) {
            return ExpectedType {
                expected: "int".to_string(),
                format: Some("safeint"),
            };
        }
        return ExpectedType {
            expected: "number".to_string(),
            format: None,
        };
    }
    ExpectedType {
        expected: js_string(schema_type),
        format: None,
    }
}

fn special_number_received(value: Option<&Value>) -> Option<&'static str> {
    let value = value.and_then(Value::as_f64)?;
    if value.is_nan() {
        return Some("NaN");
    }
    if !value.is_finite() {
        return Some("Infinity");
    }
    None
}

/// The `code` parameter of `formatSizeIssueMessage` (`"too_big" | "too_small"`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SizeIssueCode {
    TooBig,
    TooSmall,
}

fn format_size_issue_message(
    code: SizeIssueCode,
    origin: ToolInputTooSmallIssueOrigin,
    limit: f64,
    inclusive: bool,
) -> String {
    let comparison = if code == SizeIssueCode::TooBig {
        if inclusive { "<=" } else { "<" }
    } else if inclusive {
        ">="
    } else {
        ">"
    };
    let label = if code == SizeIssueCode::TooBig {
        "Too big"
    } else {
        "Too small"
    };
    let unit = match origin {
        ToolInputTooSmallIssueOrigin::String => Some("characters"),
        ToolInputTooSmallIssueOrigin::Array => Some("items"),
        ToolInputTooSmallIssueOrigin::Number => None,
    };
    let origin = origin.as_str();
    let limit = to_js_string(limit);
    if let Some(unit) = unit {
        return format!("{label}: expected {origin} to have {comparison}{limit} {unit}");
    }
    format!("{label}: expected {origin} to be {comparison}{limit}")
}

fn format_issue_values(values: &[Value], separator: &str) -> String {
    values
        .iter()
        .map(format_issue_value)
        .collect::<Vec<_>>()
        .join(separator)
}

fn format_issue_value(value: &Value) -> String {
    if let Value::String(text) = value {
        return format!("\"{text}\"");
    }
    js_string(value)
}

fn format_received_type(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Number(number)) => {
            if number.as_f64().is_some_and(f64::is_nan) {
                "NaN"
            } else {
                "number"
            }
        }
        Some(Value::Array(_)) => "array",
        Some(Value::Null) => "null",
        Some(Value::Object(_)) => "object",
        Some(Value::String(_)) => "string",
        Some(Value::Bool(_)) => "boolean",
    }
}

/// JavaScript's `String(value)` for a JSON value: an array joins its elements with `","`
/// (`null` elements print empty), an object prints `[object Object]`.
pub(crate) fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => match number.as_f64() {
            Some(number) => to_js_string(number),
            None => number.to_string(),
        },
        Value::Array(items) => items
            .iter()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_string(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::ToolInputValidationPathSegment::{Index, Key};
    use super::*;

    fn key(text: &str) -> ToolInputValidationPathSegment {
        Key(text.to_string())
    }

    fn printed<T: Serialize>(value: &T) -> String {
        zc_json::stringify::stringify(value).expect("an issue always serializes")
    }

    // Each row: what `JSON.stringify` printed for the original's issue (lanes/t8/step5_probe.ts).
    #[test]
    fn issue_builders_print_the_original_issues() {
        let cases = [
            (
                printed(&create_invalid_type_issue(
                    None,
                    &json!("string"),
                    &[key("a")],
                )),
                r#"{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received undefined"}"#,
            ),
            (
                printed(&create_invalid_type_issue(
                    Some(&json!(1.5)),
                    &json!("integer"),
                    &[],
                )),
                r#"{"expected":"int","format":"safeint","code":"invalid_type","path":[],"message":"Invalid input: expected int, received number"}"#,
            ),
            (
                printed(&create_invalid_type_issue(
                    Some(&json!("x")),
                    &json!("integer"),
                    &[Index(0)],
                )),
                r#"{"expected":"number","code":"invalid_type","path":[0],"message":"Invalid input: expected number, received string"}"#,
            ),
            (
                printed(&create_invalid_type_issue(
                    Some(&json!(null)),
                    &json!(["string", "number"]),
                    &[],
                )),
                r#"{"expected":"string,number","code":"invalid_type","path":[],"message":"Invalid input: expected string,number, received null"}"#,
            ),
            (
                printed(&create_invalid_type_issue(
                    Some(&json!({})),
                    &json!({ "a": 1 }),
                    &[],
                )),
                r#"{"expected":"[object Object]","code":"invalid_type","path":[],"message":"Invalid input: expected [object Object], received object"}"#,
            ),
            (
                printed(&create_invalid_type_issue(
                    Some(&json!([1])),
                    &json!("object"),
                    &[key("k"), Index(2)],
                )),
                r#"{"expected":"object","code":"invalid_type","path":["k",2],"message":"Invalid input: expected object, received array"}"#,
            ),
            (
                printed(&create_invalid_type_issue(
                    Some(&json!(true)),
                    &json!("unknown"),
                    &[],
                )),
                r#"{"expected":"unknown","code":"invalid_type","path":[],"message":"Invalid input: expected unknown, received boolean"}"#,
            ),
            (
                printed(&create_invalid_value_issue(
                    &[
                        json!(1),
                        json!("a"),
                        json!(null),
                        json!(true),
                        json!([1, [2, null]]),
                        json!({ "x": 1 }),
                    ],
                    &[key("p")],
                )),
                r#"{"code":"invalid_value","values":[1,"a",null,true,[1,[2,null]],{"x":1}],"path":["p"],"message":"Invalid option: expected one of 1|\"a\"|null|true|1,2,|[object Object]"}"#,
            ),
            (
                printed(&create_invalid_value_issue(&[json!(2.5)], &[])),
                r#"{"code":"invalid_value","values":[2.5],"path":[],"message":"Invalid input: expected 2.5"}"#,
            ),
            (
                printed(&create_unrecognized_keys_issue(&["a".to_string()], &[])),
                r#"{"code":"unrecognized_keys","keys":["a"],"path":[],"message":"Unrecognized key: \"a\""}"#,
            ),
            (
                printed(&create_unrecognized_keys_issue(
                    &["a".to_string(), "b".to_string()],
                    &[key("x"), Index(0)],
                )),
                r#"{"code":"unrecognized_keys","keys":["a","b"],"path":["x",0],"message":"Unrecognized keys: \"a\", \"b\""}"#,
            ),
            (
                printed(&create_too_small_issue(
                    ToolInputTooSmallIssueOrigin::String,
                    0.0,
                    &[],
                    Some(CreateTooSmallIssueOptions {
                        exact: Some(true),
                        inclusive: Some(false),
                    }),
                )),
                r#"{"origin":"string","code":"too_small","minimum":0,"inclusive":false,"exact":true,"path":[],"message":"Too small: expected string to have >0 characters"}"#,
            ),
            (
                printed(&create_too_small_issue(
                    ToolInputTooSmallIssueOrigin::Array,
                    2.0,
                    &[key("l")],
                    None,
                )),
                r#"{"origin":"array","code":"too_small","minimum":2,"inclusive":true,"path":["l"],"message":"Too small: expected array to have >=2 items"}"#,
            ),
            (
                printed(&create_too_small_issue(
                    ToolInputTooSmallIssueOrigin::Number,
                    1.5,
                    &[],
                    Some(CreateTooSmallIssueOptions {
                        exact: None,
                        inclusive: Some(false),
                    }),
                )),
                r#"{"origin":"number","code":"too_small","minimum":1.5,"inclusive":false,"path":[],"message":"Too small: expected number to be >1.5"}"#,
            ),
            (
                printed(&create_too_big_issue(
                    ToolInputTooBigIssueOrigin::Number,
                    10.0,
                    &[],
                    Some(CreateTooBigIssueOptions {
                        exact: None,
                        inclusive: Some(false),
                    }),
                )),
                r#"{"origin":"number","code":"too_big","maximum":10,"inclusive":false,"path":[],"message":"Too big: expected number to be <10"}"#,
            ),
            (
                printed(&create_too_big_issue(
                    ToolInputTooBigIssueOrigin::String,
                    5.0,
                    &[],
                    Some(CreateTooBigIssueOptions {
                        exact: Some(true),
                        inclusive: None,
                    }),
                )),
                r#"{"origin":"string","code":"too_big","maximum":5,"inclusive":true,"exact":true,"path":[],"message":"Too big: expected string to have <=5 characters"}"#,
            ),
            (
                printed(&create_too_big_issue(
                    ToolInputTooBigIssueOrigin::Array,
                    0.5,
                    &[Index(3)],
                    None,
                )),
                r#"{"origin":"array","code":"too_big","maximum":0.5,"inclusive":true,"path":[3],"message":"Too big: expected array to have <=0.5 items"}"#,
            ),
            (
                printed(&create_invalid_union_issue(
                    vec![vec![create_custom_issue("m", &[]).into()], Vec::new()],
                    &[key("u")],
                )),
                r#"{"code":"invalid_union","errors":[[{"code":"custom","path":[],"message":"m"}],[]],"path":["u"],"message":"Invalid input"}"#,
            ),
            (
                printed(&create_custom_issue("msg", &[Index(1)])),
                r#"{"code":"custom","path":[1],"message":"msg"}"#,
            ),
            (
                printed(&create_invalid_format_issue(
                    "url",
                    "Invalid URL",
                    &[key("u")],
                    None,
                )),
                r#"{"code":"invalid_format","format":"url","path":["u"],"message":"Invalid URL"}"#,
            ),
            (
                printed(&create_invalid_format_issue(
                    "regex",
                    "m",
                    &[],
                    Some(CreateInvalidFormatIssueOptions {
                        origin: Some(ToolInputInvalidFormatIssueOrigin::String),
                        pattern: Some("/a/".to_string()),
                    }),
                )),
                r#"{"origin":"string","code":"invalid_format","format":"regex","pattern":"/a/","path":[],"message":"m"}"#,
            ),
            (
                printed(&create_invalid_format_issue(
                    "regex",
                    "m",
                    &[],
                    Some(CreateInvalidFormatIssueOptions {
                        origin: Some(ToolInputInvalidFormatIssueOrigin::String),
                        pattern: None,
                    }),
                )),
                r#"{"origin":"string","code":"invalid_format","format":"regex","path":[],"message":"m"}"#,
            ),
        ];
        for (index, (actual, expected)) in cases.iter().enumerate() {
            assert_eq!(actual, expected, "case {index}");
        }
    }

    #[test]
    fn the_union_round_trips_and_reads_its_shared_members() {
        let issues: Vec<ToolInputValidationIssue> = vec![
            create_custom_issue("c", &[key("a")]).into(),
            create_invalid_type_issue(None, &json!("string"), &[Index(0)]).into(),
            create_too_big_issue(ToolInputTooBigIssueOrigin::Array, 1.0, &[], None).into(),
            create_invalid_union_issue(
                vec![vec![create_custom_issue("m", &[]).into()]],
                &[key("u")],
            )
            .into(),
        ];
        let text = printed(&issues);
        let parsed: Vec<ToolInputValidationIssue> =
            serde_json::from_str(&text).expect("the printed issues parse back");
        assert_eq!(parsed, issues);
        let codes: Vec<&str> = issues.iter().map(ToolInputValidationIssue::code).collect();
        assert_eq!(
            codes,
            ["custom", "invalid_type", "too_big", "invalid_union"]
        );
        assert_eq!(issues[1].path(), [Index(0)].as_slice());
        assert_eq!(issues[3].message(), "Invalid input");
    }
}
